//! Serial bridge for flashing the Omnimotion board without its USB-C port.
//!
//! Plug this board's native USB port into the computer. Wire J5 on the
//! Omnimotion board to this board's GPIO17 and GPIO18 and to GND. Anything the
//! computer sends reaches the Omnimotion board's ROM bootloader, and the reply
//! comes back. The two boards share a ground through J5 and must not share
//! their 3.3 V or 5 V rails.

#![no_std]
#![no_main]

use esp_backtrace as _;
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
        .with_tx(peripherals.GPIO17) // J5 pin 3, U0RXD on the Omnimotion board
        .with_rx(peripherals.GPIO18); // J5 pin 2, U0TXD on the Omnimotion board

    let mut buf = [0u8; 64];
    loop {
        if let Ok(byte) = usb.read_byte() {
            write_all(&mut uart, &[byte]);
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
