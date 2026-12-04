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

Use the pins printed `1` and `2` on the Super Mini, whatever their position:
the pin order differs between Super Mini clones. Leave the pins printed TX and
RX alone: those are GPIO43 and GPIO44, the chip's console. To confirm the pin,
measure it against GND while the bridge runs: GPIO1 sits at 3.3 V, because a
UART's TX line idles high.

## Setup

These steps are for Linux and need the ESP toolchain, installed as described
in [`software/README.md`](../../../README.md). espflash builds against libudev:

```bash
sudo apt install pkg-config libudev-dev
source ~/export-esp.sh
cargo install espflash --locked
```

Serial ports belong to the `dialout` group (`uucp` on Arch). Add yourself once,
then log out and back in:

```bash
sudo usermod -aG dialout "$USER"
```

## Flash the bridge

Connect the Super Mini to the computer with a data-capable USB-C cable. It
appears as `/dev/ttyACM0` (check with `ls /dev/ttyACM*`). If no port appears,
unplug the cable, hold the BOOT button, plug the cable back in, then release
BOOT.

Build and flash the bridge from its own folder:

```bash
cd software/firmware/crates/usb-serial-bridge
source ~/export-esp.sh
cargo run --release
```

Run it from this folder: its `.cargo/config.toml` flashes with espflash's
default partition table. Run from `software/firmware`, cargo would use the
Omnimotion board's 16 MB partition table, which doesn't fit the Super Mini's
4 MB of flash. If several serial ports are present, espflash asks which one to
use.

The bridge stays on this board. You only need to reflash it when you change
`src/main.rs`.

### Check the bridge

Unplug the Super Mini and plug it back in without holding BOOT, then open its
port:

```bash
picocom -b 115200 --lower-rts --lower-dtr /dev/ttyACM0
```

Until espflash connects, the bridge prints a status line once a second: the
bytes it sent to the UART, the bytes it received, and the receive errors. If
nothing appears, the bridge isn't running: flash it again. To test the bridge
on its own, disconnect J5, connect pin 1 to pin 2 with a wire, and type: each
key comes back, and `sent` and `received` go up together. Quit picocom with
Ctrl+A then Ctrl+X.

## Flash the Omnimotion board

### 1. Set the build variables

The firmware build requires the WiFi variables. Use your network name and
password, and choose an update token:

```bash
cd software/firmware
source ~/export-esp.sh
export OMNIMOTION_WIFI_SSID='your-network'
export OMNIMOTION_WIFI_PASSWORD='your-password'
export OMNIMOTION_OTA_TOKEN='change-me'
```

The `jog` example is the first program to run on a new board. To flash a
different example, change `jog` in step 4.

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

From `software/firmware`, in the shell from step 1, point espflash at the
bridge's port and at the only speed the bridge runs at, then flash:

```bash
export ESPFLASH_PORT=/dev/ttyACM0 ESPFLASH_BAUD=115200
cargo run --release --example jog -- --before no-reset --after no-reset
```

The workspace runner adds the board's partition table (`partitions.csv`, which
is why this must run from `software/firmware`) and boots `ota_0`.
`--before no-reset` and `--after no-reset` stop espflash from toggling the
bridge's reset lines, and leave the board in download mode until you reset it
yourself.

Flashing takes a few minutes at 115 200 baud. When espflash reports that
flashing is complete, it opens a monitor that stays empty, because the board
logs to USB-C only (see Limitations). Quit it with Ctrl+C.

### 5. Start the board

Tap SW1 to reset the board. It now runs the new firmware.

## Check the connection

With the board in download mode (step 3), this prints its chip information
through the bridge:

```bash
espflash board-info --port /dev/ttyACM0 --baud 115200 \
  --before no-reset --after no-reset
```

## Troubleshooting

- **No port in `ls /dev/ttyACM*`:** use a data cable, not a charge-only
  cable. Hold BOOT while plugging in, as described above.
- **Permission denied on `/dev/ttyACM0`:** you are not in the `dialout` group
  yet, or have not logged out and back in since joining it.
- **`partitions.csv` not found:** run the board's `cargo run` from
  `software/firmware`, and the bridge's from its own folder.
- **espflash cannot connect or times out:** check the wiring. Pin 1 must go to
  J5 pin 3 and pin 2 to J5 pin 2, and GND must be shared. Check that the board
  is in download mode (step 3), and that `ESPFLASH_BAUD` is 115200. If it still
  fails, ModemManager may be probing the port: `sudo systemctl stop
  ModemManager`.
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
  `src/main.rs` and setting `ESPFLASH_BAUD` to the same value.
