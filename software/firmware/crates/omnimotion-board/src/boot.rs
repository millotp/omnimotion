use embassy_executor::Spawner;
use esp_hal::interrupt::software::{SoftwareInterrupt, SoftwareInterruptControl};
use esp_hal::peripherals::{CPU_CTRL, SW_INTERRUPT, SYSTIMER};
use esp_hal::system::Stack;
use esp_hal::timer::systimer::SystemTimer;
use esp_rtos::embassy::Executor;
use static_cell::StaticCell;

use crate::storage::park;

/// Opening or writing NVS on this core holds two 4 kB flash sectors on its
/// stack at once (esp-nvs's page and esp-storage's sector buffer), on top of
/// the interrupts this core serves.
const APP_CORE_STACK: usize = 32 * 1024;

/// esp-rtos's highest thread priority.
const BOARD_CORE_PRIORITY: usize = 31;

/// The scheduler's own peripherals, so an application never has to name esp-rtos.
/// Built by [`crate::split!`].
pub struct Rtos {
    #[doc(hidden)]
    pub systimer: SYSTIMER<'static>,
    #[doc(hidden)]
    pub software_interrupt: SW_INTERRUPT<'static>,
    #[doc(hidden)]
    pub cpu_control: CPU_CTRL<'static>,
}

/// What the second core needs to start: esp-rtos's interrupt, the interrupt
/// that holds it during flash operations, and the core control.
struct SecondCore {
    scheduler: SoftwareInterrupt<'static, 1>,
    hold: park::HoldCore1,
    cpu_control: CPU_CTRL<'static>,
}

/// esp-rtos requires this on the first core. Flash operations on the second
/// core hold this one from here on.
fn start_scheduler(rtos: Rtos) -> SecondCore {
    // SYSTIMER for embassy time, so it never contends with the step ISR on TIMG0.
    let systimer = SystemTimer::new(rtos.systimer);
    let software_interrupt = SoftwareInterruptControl::new(rtos.software_interrupt);
    esp_rtos::start(systimer.alarm0, software_interrupt.software_interrupt0);
    park::install_core0(software_interrupt.software_interrupt3);
    SecondCore {
        scheduler: software_interrupt.software_interrupt1,
        hold: software_interrupt.software_interrupt2,
        cpu_control: rtos.cpu_control,
    }
}

fn spawn_supervision(spawner: Spawner) {
    spawner.spawn(crate::motion::supervisor::supervise().expect("fault supervisor spawned once"));
    spawner.spawn(crate::diag::watchdog::beat().expect("beat task spawned once"));
}

/// Runs the board's executor on the calling core and never returns. The step
/// ISR, the queue refill and the application all share that core.
pub fn boot(rtos: Rtos, init: impl FnOnce(Spawner)) -> ! {
    let _ = start_scheduler(rtos);
    static EXECUTOR: StaticCell<Executor> = StaticCell::new();
    EXECUTOR.init(Executor::new()).run(|spawner| {
        spawn_supervision(spawner);
        init(spawner);
    })
}

/// Runs the board's executor on the second core and returns with the calling
/// core free for the application. The tick ISR is installed by whichever core
/// calls `stepper::start`, so building the `Board` inside `init` pins step
/// generation to the second core too.
pub fn boot_on_second_core(rtos: Rtos, init: impl FnOnce(Spawner) + Send + 'static) {
    let SecondCore {
        scheduler,
        hold,
        cpu_control,
    } = start_scheduler(rtos);
    static STACK: StaticCell<Stack<APP_CORE_STACK>> = StaticCell::new();
    esp_rtos::start_second_core(
        cpu_control,
        scheduler,
        STACK.init(Stack::new()),
        move || {
            park::install_core1(hold);
            // esp-rtos runs an unpinned thread (the radio's) on the core whose
            // task has the lower priority, and both main tasks start at zero:
            // a WiFi thread would preempt the board's executor for up to a
            // time slice, and the endstop sampling with it. At the top, this
            // core lends radio threads only the time its executor sleeps.
            esp_rtos::CurrentThreadHandle::get().set_priority(BOARD_CORE_PRIORITY);
            static EXECUTOR: StaticCell<Executor> = StaticCell::new();
            EXECUTOR.init(Executor::new()).run(|spawner| {
                spawn_supervision(spawner);
                init(spawner);
            })
        },
    );
    // Until its handler is in, a flash operation here could not hold it.
    park::wait_for_core1();
}
