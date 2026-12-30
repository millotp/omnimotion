# Omnimotion firmware

Motion control for the Omnimotion board: an ESP32-S3-WROOM-1-N16R8 driving three
TMC2209 axes (M0-M2) over a shared single-wire UART bus, or the two-axis
[Omnimotion Lite](#omnimotion-lite). Endstops, DIAG and the
driver enable are all on direct GPIOs — there is no port expander and no
external ADC.

The board this drives is in [`../hardware/`](../hardware/README.md). Its
operating limits (supply, current and USB budget) are listed once,
in [Known risks and open items](../hardware/boards/omnimotion/DESIGN_NOTES.md#known-risks-and-open-items).

The firmware is written in Rust. The motion logic runs and is tested on any
computer; only the code that touches the ESP32-S3 needs Espressif's toolchain.

**On this page:** [Quick start](#quick-start) ·
[Workspaces](#workspaces) · [Building the firmware](#building-the-firmware) ·
[Omnimotion Lite](#omnimotion-lite) ·
[Simulator](#simulator) · [How motion works](#how-motion-works) ·
[Faults, endstops and homing](#faults-endstops-and-homing) ·
[Inventory and self-check](#inventory-and-self-check) ·
[Flash layout and stored data](#flash-layout-and-stored-data) ·
[WiFi and over-the-air updates](#wifi-and-over-the-air-updates) ·
[Dependencies](#dependencies)

## Quick start

An application is an async task that starts the board and then commands it.
Building and flashing it needs the ESP toolchain, set up in
[Building the firmware](#building-the-firmware).

```rust
#[embassy_executor::task]
async fn board_task(pins: BoardPins) {
    let mut board = Board::start(pins, Config::default())
        .await
        .expect("board startup");
    println!("{}", board.inventory);

    board.motion.jog(0, 20.0).await.unwrap();
}
```

`Board::start` surveys what is fitted, checks the supply, configures every
driver that answered, zeroes the axes and enables the outputs. `Config::default()`
is a 200-step motor on 16 microsteps driving a 40 mm/rev belt with no endstops
fitted, so override only what differs:

```rust
Config {
    axes: [AxisConfig {
        steps_per_unit: steps_per_mm(200, 16, 40.0).unwrap(),
        max_velocity: 60.0,
        max_acceleration: 600.0,
        min_velocity: 2.0,
        travel: Some(Travel { min: 0.0, max: 200.0 }), // None turns without end
    }; AXES],
    drivers: [DriverConfig {
        run_current_ma: 700.0,
        ..DriverConfig::default()
    }; AXES],
    ..Config::default()
}
```

`Board::new` surveys without the checks, the driver configuration or the
enable; `board.enable()` does the rest later and can be retried, which `start`
cannot (the step ISR can only be installed once). `board.configure()` is
`enable` without turning the outputs on, and `configure_when_ready` retries it
every second for a machine that may boot on USB alone.

## Workspaces

| Path | Toolchain | Contents |
| --- | --- | --- |
| `software/` | host stable | `omnimotion`: planner, step engine, units, homing and fault logic, persistence records, TMC2209 driver |
| `software/firmware/` | `esp` (Xtensa) | `omnimotion-board`, the examples and `usb-serial-bridge` |
| `software/sim/` | host stable (and wasm32) | the board in simulation, for an application's simulator |

Nothing in `software/` depends on `esp-hal`, so the motion logic is tested
without the cross toolchain, board or motors:

```bash
mise run test
```

The step engine is driven tick by tick to assert exact arrival and that no axis
drifts more than one step from its share of the move; the TMC2209 driver runs
against an emulator that echoes on the wire like the real half-duplex bus.

### How the two crates line up

The host crate `omnimotion` decides; the board crate `omnimotion-board` reads
pins and calls it. Both are organised by the same four concerns:

| `omnimotion` | `omnimotion-board` | Concern |
| --- | --- | --- |
| `motion/` planner, engine, units, homing, abort, stall | `motion/` `Motion`, stepper, homing, stall, supervisor | Moving the axes and stopping them |
| `machine/` lifecycle, control, fault, persistence, log | `control`, `storage/` NVS, persistence, flash lock | Job state, commands and what survives a reboot |
| `devices/` tmc2209, endstop, power, inventory, check | `diag/` inventory, check, health, log, panic, watchdog; `pins` | The parts on the board |
| `net/` http, ota | `net/` WiFi, http, the update endpoint, OTA slots | Talking to the board and updating it |

`omnimotion-board`'s root holds the entry points: `board` (`Board`, `Config`),
`boot` and `pins` (`BoardPins`, `split!`).

If you want to change the code, the coding guidelines it follows are in
[`AGENTS.md`](AGENTS.md).

## Building the firmware

The ESP32-S3 is Xtensa, so it needs Espressif's Rust fork. No nightly required.

```bash
mise install                     # espup and espflash, among others
mise run setup                   # installs the "esp" toolchain and ~/export-esp.sh

mise run firmware:build -- jog
mise run firmware:flash -- jog   # flashes and opens a monitor
```

Every build needs the three `OMNIMOTION_*` variables of
[WiFi and over-the-air updates](#wifi-and-over-the-air-updates), exported or in `.env`
at the repository root. To call `cargo` yourself, source `~/export-esp.sh` first.

To flash without using the board's USB-C port, go through a second ESP32-S3
board with the [USB serial bridge](firmware/crates/usb-serial-bridge/README.md).

The examples are `check` (wiring self-check, for bring-up), `jog` (start here
on a new board), `home` (both homing modes), `control_plane` (a command queue
across cores) and `ota` (WiFi, updates and a persisted record).

`rust-toolchain.toml` selects the `esp` channel and `.cargo/config.toml` sets
the target and `build-std`. `cargo clippy --all-targets` cannot link a test
harness for a bare-metal target, so use `--lib --examples`. The linker warning
about a "LOAD segment with RWX permissions" is how ESP32 IRAM works.

### Omnimotion Lite

The `lite` feature builds for the [Omnimotion Lite](../hardware/boards/omnimotion-lite/README.md);
without it, the build is for the full board.

```bash
mise run firmware:flash -- jog --features lite
mise run firmware:ota -- 192.168.1.42 --features lite
```

An application turns it on in its `omnimotion-board` dependency. `AXES` is then 2 and
`ENDSTOPS` 0, and `Board` has no `out1`, `out2`, `i2c` or `ain_mv`, so using what the
board lacks does not compile. Homing is by StallGuard only. The updater cannot tell
the two boards apart: send each its own build.

`storage::sd::Card::new(sd_slot!(peripherals))` lists, reads, creates, appends to and
removes the files in the top folder of a FAT-formatted microSD card. New files get
names of eight letters, a dot and three more at most. The calls block, for about a second
without a card. The slot is apart from `Board` so that the application's core can make them.

### Virtual hardware

Building `omnimotion-board` with the `virtual-hardware` feature runs an
application on a board with nothing attached: the TMC2209s are emulated
(`virtual_hardware::fit_drivers` picks the sockets), VMOTOR reads 24 V, and
the endstops come from a `virtual_hardware::Sensors`
model fed the step counters. The self-check passes. Never enable it for a board
that drives real motors.

## Simulator

`software/sim/` runs an application's firmware, unchanged, on the host or in a
browser. It is its own workspace, meant to be built into an application's
simulator:

| Crate | What it is |
| --- | --- |
| `core` (`omnimotion-sim`) | The virtual clock, both cores' executors, the peripherals the board uses, an emulated TMC2209 socket per axis, NVS, MCU resets, a heap that resets the MCU when the firmware overruns its budget, and a hybrid stepper model that counts missed steps |
| `board` (`omnimotion-board-sim`) | The real `omnimotion-board` sources through `#[path]`, with only boot, network and storage replaced |
| `shims/*` | Stand-ins for `esp-hal`, `esp-rtos`, `esp-alloc`, `esp-println`, `esp-backtrace`, `esp-bootloader-esp-idf` and `embassy-net` |

The application implements `omnimotion_sim::Plant` for its machine, calls
`omnimotion_sim::install`, then its firmware's `main`, then `run_until` to
advance virtual time. Its workspace points the chip crates at the shims and
`omnimotion-board` at `omnimotion-board-sim`. Check this workspace with
`cd software/sim && cargo clippy --all-targets && cargo test`, which
runs the board through its fault handling in `board/tests/faults.rs`. The board
crate's `lite` feature simulates the Lite. Its microSD card is `World::card`.

## How motion works

A 40 kHz timer tick (`omnimotion::TICK_HZ`) on TIMG0 runs the step engine from
IRAM. Each tick advances a 32-bit NCO by the current segment's rate; an
overflow is one master step, which Bresenham distributes across the axes, and
all step edges land in one GPIO register write. Positions are counted as steps
happen, so they stay exact when a move is aborted. The ceiling is one step per
tick on the dominant axis: 40 k steps/s, about 750 rpm at 1/16 microstepping.

Moves are sliced into segments of about 1 ms that a task feeds through a
16-deep queue, so memory does not depend on move length. A queue underrun
latches a fault. `motion::step_timing()` reports how late the ISR has run.

`Motion::abort_handle()` returns a cloneable handle usable from either core;
its `wait` completes once the ISR has stopped and published its exact position.
An abort stops the step train dead, which a heavy load cannot follow, so
`request_stop` instead plans a deceleration ramp from where the move is. `hold`
does the same and also ends every later move at once until `release`: use it for
an operator's Stop, which may land between two moves of one command.
Dropping a move's future, as `with_timeout` and `select` do, aborts it.

`Motion::follow` runs through many points without stopping at each, for a curve.
It takes them from a closure, plans up to 64 legs ahead, and slows down only where
the path turns: no axis changes speed at once by more than its `min_velocity`, and
turning and speeding up share its `max_acceleration`. Give the points unrounded,
as rounding to steps reads as turns; points closer than 2 ms are merged. A
point's `seconds` caps the speed up to it. Points that come late slow the axes to
rest instead of latching an underrun. `request_stop` stops along the path, and
`Followed::points` says which point to carry on from.

`ControlPlane` carries commands, completions and a `StatusSnapshot` between the
cores. A `Stop` goes ahead of the commands already waiting and marks them
`cancelled`. `Lifecycle` owns the job transitions (run, pause at a safe boundary,
stop, restore from a checkpoint).

### Choosing the core

```rust
#[esp_hal::main]
fn main() -> ! {
    let peripherals = esp_hal::init(config);
    let (rtos, pins) = omnimotion_board::split!(peripherals);
    omnimotion_board::boot(rtos, |spawner| {
        spawner.spawn(board_task(pins).expect("board task spawned once"))
    });
}
```

`boot` runs the board on the calling core and never returns.
`boot_on_second_core` runs it on the second core and returns, leaving the first
to the application, which is where WiFi belongs: the tick has a 25 µs budget.
The tick ISR is installed on whichever core builds the `Board`, so building it
on the wrong core silently moves step generation there. `split!` is a macro
because only a local binding can be partially moved out of.

## Faults, endstops and homing

`boot` spawns a supervisor that polls every 2 ms while `DRV_EN` is high and
feeds a five-second watchdog. `Endstop`, `Diag`, `Underrun`,
`MotionEngine`, `Driver` and `Supply` faults latch, abort the queue, drop
`DRV_EN` and switch OUT1 and OUT2 off. `board.faults.clear` releases the latch
only once the drivers are off and the cause is gone; OUT1 and OUT2 then stay off
until the application calls `set_on` again, which returns false while a fault
is latched. Await `board.faults.wait_for_fault()` beside a motion
future to react to one.

With `Config::idle_off` set, the supervisor also drops `DRV_EN` once nothing has
moved for that long, so motors left on do not cook. It is `None` by default,
as an axis that would fall must stay held. A move asked for with the outputs off
returns `MotionError::DriversDisabled`; `board.enable()` turns them back on.

`Config::endstops` takes one `EndstopConfig` per connector (J11–J16; the Lite has none). A switch
needs three agreeing samples, a hall sensor one. A `Limit`
endstop (`EndstopConfig::switch_limit(axis, TravelEnd::Max)`) stands at one end of
an axis and latches `Fault::Endstop`; a `Reference` is a datum the machine drives into on purpose,
which homing and rotary index sensors need. An axis parked on its limit is freed with
`board.faults.clear_to_back_off`: that limit stops faulting until its switch has
released once, and meanwhile a move further into it returns `MotionError::OnLimit`.
`supervisor::endstops_triggered()` reads them from any core, and `motion::sample_endstops` samples them from the
step ISR during a move.

`board.home(axis, &config)` homes one axis against `HomingSensor::StallGuard`
(sensorless, pushing into the frame) or `HomingSensor::Endstop`. The axis backs
off the stop and zeroes at the backoff point. StallGuard reconfigures the
driver for the pass and puts it back; an endstop pass homes at running current.

`motion.homed(axis)` is true from a successful `home` until the outputs go off,
`motion.zero` moves the origin or another homing starts. A hard abort keeps it,
though a heavy load may have slipped: home again after one. An axis with a
`travel` refuses absolute targets until it is homed (`MotionError::NotHomed`);
from then on a move past either end returns `MotionError::OutOfTravel` and a `jog`
stops at the end. Relative moves of an axis that is not homed are not checked.

`board.stall_move` and `omnimotion::motion::stall` measure where a motor gives
up, by watching `SG_RESULT` through rising speeds or accelerations.

## Inventory and self-check

`Board::new` leaves what is fitted in `board.inventory`:

```text
board inventory
  power      bulk 23.99 V
  oled       0x3c responding
  drivers    M0 tmc2209, M1 tmc2209, M2 silent
```

VMOTOR is not switched, so a TMC2209 only answers on bulk power; `configure`
surveys again once power is confirmed and configures only the axes that
answered. Moves on a missing axis return `MotionError::AxisUnavailable`.
`board.poll_drivers` reads each driver's `DRV_STATUS` and `GSTAT`, and trips
`Fault::Driver` on a short, overtemperature or reset.

`board.check()`, flashed as the `check` example, proves the wiring without
energising a motor. It reads each driver's view of its STEP, DIR, ENN, DIAG and
MS1/MS2 pins back over UART, and judges each endstop against `Config::endstops`.
The 3V3 and 5V rails, TP15, the outputs, the RGB pixels and the coils are
outside its reach and stay on the hardware bring-up list. The judgement lives in
`omnimotion::devices::check` and is tested on the host.

`diag::log` keeps the newest 4 KB of console lines in RTC memory that survives
a panic or watchdog reset. The crate brings the panic handler, so an application
must not have one: it logs the place, the message and the return addresses (for
`addr2line`), prints them and resets. To turn a hang of either core into a reset
too, spawn `diag::watchdog::run(rwdt)` on the application's core once its start-up is
done; the chip resets after 10 s without a sign of life.

## Status pixel

`Board::new` starts a task that drives the on-board pixel D5 over RMT on
GPIO48: green fading in and out every 3 s while the board is up, blue blinking
at 5 Hz while an update is received, red blinking at 1 Hz while WiFi is
disconnected, and a cyan double pulse once a second while the application has
called `diag::status::set_running(true)`, which it does for as long as its job
(weaving, say) runs. D5 is the first pixel of the
J20 chain (J4 on the Lite). `diag::status::set_strip` gives the colours of up to 60 pixels
behind it; they are sent when they change and once a second. The patterns live in `omnimotion::devices::status`
and are tested on the host; `PEAK` caps the brightness.

## Flash layout and stored data

`partitions.csv` serves both boards: it fits the Lite's 8 MB flash and leaves the rest of
the full board's 16 MB unused. The runner passes it to espflash.

| Partition | Offset | Size | Holds |
| --- | --- | --- | --- |
| `nvs` | `0x9000` | 128 kB | Settings and checkpoints |
| `web` | `0x29000` | 128 kB | Gzipped web assets for the application, NVS-formatted |
| `phy_init` | `0x49000` | 4 kB | Radio calibration |
| `otadata` | `0x4A000` | 8 kB | Which app slot boots, and whether it is on trial |
| `ota_0` | `0x50000` | 3.8 MB | The application, when flashed over USB |
| `ota_1` | `0x420000` | 3.8 MB | The other slot for over-the-air updates |

There is no factory slot: the runner flashes `ota_0` and erases `otadata`, so
a USB flash always boots what it just wrote.

Settings go through `storage::persistence::TransactionalStore`. Each record
alternates between two NVS keys with a header carrying its kind, schema
version, a `u64` generation and a CRC-32, so an interrupted write leaves the
previous copy, and corrupt, missing and newer-schema records are reported
rather than replaced by defaults. Migration is the application's: load the old
schema, convert, save the new one.

A flash write stalls both cores: `Store` holds the other core in an IRAM
handler for the duration, so the step ISR stalls too. `Store` therefore returns
`StorageError::Moving` while a move runs, for reads as well, and
`TransactionalStore::save` refuses unless motion is drained and the `Lifecycle` is idle or
paused at a safe boundary. Never reach the flash with interrupts off, and never
write it from a host or HTTP task directly; enqueue a request instead.

`tools/pack_web.py path/to/web` gzips a UI into `build/web.bin` for
`espflash write-bin 0x29000`, or `tools/ota.py --web build/web.bin HOST` sends
it over WiFi.

## WiFi and over-the-air updates

`net::start` joins WiFi and serves `POST /ota` (an `espflash save-image` app
image) and `POST /web` (the web partition image) on port 4610, both behind the
`X-API-Key` token. Call it from the first core after `boot_on_second_core`; it
returns the `embassy_net::Stack` for the application's own sockets.

```bash
export OMNIMOTION_WIFI_SSID='network'
export OMNIMOTION_WIFI_PASSWORD='password'
export OMNIMOTION_OTA_TOKEN='change-me'

mise run firmware:flash -- ota           # first time: over USB
mise run firmware:ota -- 192.168.1.42    # every time after that
```

The build fails if the network name or token is unset, so an image that could
never be updated again is never flashed. The board checks the image header
before erasing anything, writes the inactive slot, and reboots. There is no
TLS: the token stops mistakes on a home network, not an attacker.

An update rolls back by itself. It boots as `PendingVerify`, marks itself
`Valid` once it has an IP address, and marks itself `Invalid` and resets if it
has none after two minutes, so a bad image costs a reboot rather than a USB
cable. Do not pair this with a bootloader built with
`CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE`.

While an upload runs it holds a lease that makes every move fail with
`MotionError::Busy`; an upload that arrives during a move, or while the
application has called `set_update_block`, gets `409` and erases nothing.

## Dependencies

`esp-hal` 1.1.2 constrains everything that links against it: `esp-backtrace`
0.19, `esp-println` 0.17 and `esp-bootloader-esp-idf` 0.5 are the last versions
on that line. Upgrade them as a set.

| Crate | Why |
| --- | --- |
| `esp-hal` 1.1.2 | Bare-metal HAL; `unstable` is needed for `timer`. |
| `esp-rtos` 0.3 | Embassy time driver and executor; supersedes `esp-hal-embassy`. |
| `embassy-executor` 0.10 | `boot` hands out a `Spawner`; must match the version `esp-rtos` resolves. |
| `esp-radio` 0.18, `embassy-net` | WiFi, TCP/IP and DHCP. |
| `esp-nvs`, `esp-storage`, `embedded-storage` | NVS in pure Rust over the flash driver, and explicit sector erases for images. |
| `esp-bootloader-esp-idf` | Partition table, otadata and the app descriptor. Its `OtaUpdater` is not used: with blank otadata it can target the running slot. |
| `esp-backtrace`, `esp-println` | The return addresses and the console output of the panic handler. |
| `esp-alloc` | `esp-nvs` and esp-radio allocate. |
| `tmc2209` 0.3 | `no_std` register map, CRC and datagrams. |
| `atomic-waker` | Lock-free waker for the step ISR; embassy's takes the global critical section. |
| `embassy-sync`, `embassy-futures` | The control plane's channel and mutex, and executor-agnostic `select`. |
| `embedded-hal-async`, `embedded-io-async` | HAL-agnostic driver boundaries, so the driver is host-testable. |
| `heapless`, `static_cell` | The segment queue and the path's look-ahead, and `'static` storage without `static mut`. |
| `embedded-sdmmc`, `embedded-hal-bus` | The FAT file system of the Lite's microSD card. |
| `libm`, `crc`, `serde`, `postcard` | Float math, record checksums and compact record payloads. |

Rejected: `ramp-maker` (unmaintained, and its fixed-point generics fight the
segment representation) and `stepper` 0.6 (`embedded-hal` 0.2 era).
