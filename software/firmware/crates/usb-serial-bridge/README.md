# USB serial bridge

Flashes the Omnimotion board without its USB-C port. An ESP32-S3 Super Mini
runs this firmware and forwards bytes between its own USB-C port (seen by the
computer as a serial port) and the Omnimotion board's J5 debug UART, which is
the board's ROM bootloader.

## Hardware

- **Bridge:** ESP32-S3 Super Mini, flashed from its native USB-C port.
- **Target:** the Omnimotion board, J5 debug UART.

## Wiring

| Super Mini pin   | Omnimotion J5 pin | Signal                  |
| ---------------- | ----------------- | ----------------------- |
| 1 (GPIO1, U1TXD) | pin 3 (U0RXD)     | bridge TX to board RX   |
| 2 (GPIO2, U1RXD) | pin 2 (U0TXD)     | bridge RX from board TX |
| GND              | pin 4 (GND)       | common ground           |

Do not connect anything else:

- Leave J5 pin 1 (3V3) unconnected.
- Leave the Super Mini's 5V and 3V3 pins unconnected.
- All signal pins are 3.3 V only. Never apply 5 V to a GPIO.

Power each board from its own supply: the Omnimotion board from J2 (12–24 V
DC), the Super Mini from its USB-C port.

The Super Mini header only brings out GPIO1 to GPIO13. With the USB-C port at
the top, pin 1 and pin 2 are the third and fourth pins down the left side,
under the pins labelled TX and RX. Leave TX and RX alone: those are GPIO43 and
GPIO44, the chip's console. Use the pin labelled GND on the right side.

## Setup

These steps need the ESP toolchain, installed as described in
[`software/README.md`](../../../README.md). From `software/firmware`:

```bash
source ~/export-esp.sh
cargo install espflash --locked
```

## Flash the bridge

Build the bridge:

```bash
cd software/firmware
source ~/export-esp.sh
cargo build --release -p usb-serial-bridge
```

Connect the Super Mini to the computer with a data-capable USB-C cable. Find
its port:

```bash
ls /dev/cu.usb*
```

If no port appears, unplug the cable, hold the BOOT button, plug the cable
back in, then release BOOT. Flash the bridge, replacing `XXXX` with the port
name you found:

```bash
espflash flash --port /dev/cu.usbmodemXXXX \
  target/xtensa-esp32s3-none-elf/release/usb-serial-bridge
```

The bridge stays on this board. You only need to reflash it when you change
`src/main.rs`.

## Flash the Omnimotion board

### 1. Build the firmware

The firmware build requires the WiFi variables. Use your network name and
password, and choose an update token:

```bash
cd software/firmware
source ~/export-esp.sh
export OMNIMOTION_WIFI_SSID='your-network'
export OMNIMOTION_WIFI_PASSWORD='your-password'
export OMNIMOTION_OTA_TOKEN='change-me'
cargo build --release --example jog
```

The `jog` example is the first program to run on a new board. To flash a
different example, change `jog` in the command above and the path in step 4.

### 2. Power the board

Connect a 12–24 V DC supply to J2. Don't connect USB-C. Keep the motors
disconnected for the first flash.

### 3. Enter download mode

Board buttons: SW2 is BOOT, SW1 is RESET.

1. Hold SW2.
2. Tap SW1.
3. Release SW2.

Repeat this before every flash. The bridge cannot reset the board.

### 4. Flash

Flash through the bridge at 115 200 baud. The bridge runs at that speed only,
so `--baud 115200` is required. `--before no-reset` and `--after no-reset`
stop espflash from toggling the bridge's reset lines, and leave the board in
download mode until you reset it yourself:

```bash
espflash flash --port /dev/cu.usbmodemXXXX --baud 115200 \
  --before no-reset --after no-reset \
  --partition-table partitions.csv --target-app-partition ota_0 --erase-parts otadata \
  target/xtensa-esp32s3-none-elf/release/examples/jog
```

Flashing takes a few minutes at this speed.

### 5. Start the board

Tap SW1 to reset the board. It now runs the new firmware.

## Check the connection

With the board in download mode (step 3), this prints its chip information
through the bridge:

```bash
espflash board-info --port /dev/cu.usbmodemXXXX --baud 115200 \
  --before no-reset --after no-reset
```

## Troubleshooting

- **No port in `ls /dev/cu.usb*`:** use a data cable, not a charge-only
  cable. Hold BOOT while plugging in, as described above.
- **espflash cannot connect or times out:** check the wiring. Pin 1 must go to
  J5 pin 3 and pin 2 to J5 pin 2, and GND must be shared. Check that the board
  is in download mode (step 3), and that the command includes `--baud 115200`.
- **Flash errors partway through:** repeat step 3 and flash again.
- **Board does not start after flashing:** tap SW1.
- **The bridge restarts when the port opens:** this can happen with some
  Super Mini boards. It is harmless, and the bridge is ready again in about a
  second.

## Limitations

- **No firmware logs through the bridge.** The board's console is on its
  USB-Serial-JTAG port, which is only reachable through USB-C. Logs appear
  once the board is connected to USB-C, or after the console is changed to
  UART in `crates/omnimotion-board/Cargo.toml`.
- **Resets are manual.** J5 does not carry EN or GPIO0, so the bridge can't
  enter download mode or reset the board.
- **Speed is fixed at 115 200 baud.** Changing it requires changing `BAUD` in
  `src/main.rs` and passing the same value to espflash.
