//! Serial bridge for flashing the Omnimotion board without its USB-C port.
//!
//! Plug this board's native USB port into the computer. Wire J5 on the
//! Omnimotion board to this board's GPIO1 and GPIO2 and to GND. Anything the
//! computer sends reaches the Omnimotion board's ROM bootloader, and the reply
//! comes back. The two boards share a ground through J5 and must not share
//! their 3.3 V or 5 V rails.

#![no_std]
#![no_main]

use core::fmt::Write as _;

use esp_hal::time::{Duration, Instant};
use esp_hal::uart::{Config as UartConfig, RxError, Uart};
use esp_hal::usb_serial_jtag::UsbSerialJtag;
use esp_hal::Blocking;

esp_bootloader_esp_idf::esp_app_desc!();

// Not esp-backtrace's handler: building the whole workspace would enable it for
// omnimotion-board too, which brings its own.
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    esp_println::println!("{info}");
    loop {
        core::hint::spin_loop();
    }
}

// Flashing tools connect at 115 200 and only then change speed, so the bridge
// stays at that rate. Pass `--baud 115200` to espflash.
const BAUD: u32 = 115_200;

// Every espflash packet starts with this SLIP delimiter, and a keyboard never
// sends it.
const SLIP_END: u8 = 0xC0;

#[esp_hal::main]
fn main() -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default());

    let mut usb = UsbSerialJtag::new(peripherals.USB_DEVICE);
    let mut uart = Uart::new(peripherals.UART1, UartConfig::default().with_baudrate(BAUD))
        .expect("UART1 config")
        .with_tx(peripherals.GPIO1) // J5 pin 3, U0RXD on the Omnimotion board
        .with_rx(peripherals.GPIO2); // J5 pin 2, U0TXD on the Omnimotion board

    // Until espflash sends its first packet, print a status line once a
    // second, so a terminal shows that the bridge runs and what it forwards.
    // espflash skips these lines.
    let mut status = true;
    let (mut sent, mut received, mut errors) = (0u32, 0u32, 0u32);
    let mut last_error: Option<RxError> = None;
    let mut last = Instant::now();
    let mut buf = [0u8; 64];
    loop {
        if let Ok(byte) = usb.read_byte() {
            status &= byte != SLIP_END;
            sent += 1;
            write_all(&mut uart, &[byte]);
        }
        // A read reports any line error latched since the last read (a glitch
        // while the pins were set up, a break, noise) and leaves the FIFO for
        // the next read, so errors are counted and skipped.
        if uart.read_ready() {
            match uart.read_buffered(&mut buf) {
                Ok(n) => {
                    received += n as u32;
                    usb.write(&buf[..n]).expect("USB write");
                }
                Err(e) => {
                    errors += 1;
                    last_error = Some(e);
                }
            }
        }
        if status && last.elapsed() >= Duration::from_secs(1) {
            last = Instant::now();
            let _ = write!(
                usb,
                "\r\nusb-serial-bridge: TX GPIO1, RX GPIO2, {BAUD} baud, \
                 sent {sent}, received {received}, errors {errors}"
            );
            if let Some(e) = last_error {
                let _ = write!(usb, " (last {e:?})");
            }
            let _ = usb.write(b"\r\n");
        }
    }
}

fn write_all(uart: &mut Uart<'_, Blocking>, mut data: &[u8]) {
    while !data.is_empty() {
        let written = uart.write(data).expect("UART write");
        data = &data[written..];
    }
}
