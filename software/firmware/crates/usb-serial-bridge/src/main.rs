//! Serial bridge for flashing the Omnimotion board without its USB-C port.
//!
//! Plug this board's native USB port into the computer. Wire J5 on the
//! Omnimotion board to this board's GPIO1 and GPIO2 and to GND. Anything the
//! computer sends reaches the Omnimotion board's ROM bootloader, and the reply
//! comes back. The two boards share a ground through J5 and must not share
//! their 3.3 V or 5 V rails.

#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_hal::time::{Duration, Instant};
use esp_hal::uart::{Config as UartConfig, Uart};
use esp_hal::usb_serial_jtag::UsbSerialJtag;
use esp_hal::Blocking;

esp_bootloader_esp_idf::esp_app_desc!();

// Flashing tools connect at 115 200 and only then change speed, so the bridge
// stays at that rate. Pass `--baud 115200` to espflash.
const BAUD: u32 = 115_200;

#[esp_hal::main]
fn main() -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default());

    let mut usb = UsbSerialJtag::new(peripherals.USB_DEVICE);
    let mut uart = Uart::new(peripherals.UART1, UartConfig::default().with_baudrate(BAUD))
        .expect("UART1 config")
        .with_tx(peripherals.GPIO1) // J5 pin 3, U0RXD on the Omnimotion board
        .with_rx(peripherals.GPIO2); // J5 pin 2, U0TXD on the Omnimotion board

    // Until the computer sends a byte, announce once a second that the bridge
    // runs, so a terminal shows whether it booted. espflash skips these lines.
    let mut idle = true;
    let mut last = Instant::now();
    let mut buf = [0u8; 64];
    loop {
        if let Ok(byte) = usb.read_byte() {
            idle = false;
            write_all(&mut uart, &[byte]);
        }
        if idle && last.elapsed() >= Duration::from_secs(1) {
            last = Instant::now();
            usb.write(b"usb-serial-bridge ready: TX GPIO1, RX GPIO2, 115200\r\n")
                .expect("USB write");
        }
        if uart.read_ready() {
            let n = uart.read(&mut buf).expect("UART read");
            usb.write(&buf[..n]).expect("USB write");
        }
    }
}

fn write_all(uart: &mut Uart<'_, Blocking>, mut data: &[u8]) {
    while !data.is_empty() {
        let written = uart.write(data).expect("UART write");
        data = &data[written..];
    }
}
