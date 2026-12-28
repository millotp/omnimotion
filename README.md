# Omnimotion

A three-axis stepper controller: one PCB and the firmware that runs on it.

![Omnimotion Rev B, 3D render of the PCB](hardware/generated/omnimotion_pcb_angle.jpg)

<sub>Rev B, 73 × 84 mm, four layers. Rendered from the KiCad file with
[`render_pcb.py`](hardware/scripts/render_pcb.py); a few 3D models are stand-ins,
so connector shapes are approximate. A [top view](hardware/generated/omnimotion_pcb_top.jpg)
is alongside it.</sub>

The board is an ESP32-S3-WROOM-1-N16R8 driving three TMC2209 stepper drivers.
It has six endstop inputs, two low-side switched outputs, one analogue input, I²C headers and a USB-C port. The supply is
12–24 V DC. Specifications and the connector list are in
[`hardware/README.md`](hardware/README.md).

## Repository

| Folder | Contents |
| --- | --- |
| [`hardware/`](hardware/README.md) | KiCad schematic and PCB, the bill of materials generated from them, and [`DESIGN_NOTES.md`](hardware/DESIGN_NOTES.md) |
| [`software/`](software/README.md) | Firmware. The motion logic is tested on the host; the code that touches the ESP32-S3 is in `software/firmware/` |

| Task | Where |
| --- | --- |
| Board specifications and connectors | [`hardware/README.md`](hardware/README.md) |
| Order and assemble a board | [Building one](hardware/README.md#building-one) |
| Design rationale and limits | [`hardware/DESIGN_NOTES.md`](hardware/DESIGN_NOTES.md) |
| Edit the schematic or the PCB | [`hardware/kicad/README.md`](hardware/kicad/README.md) |
| Build, flash, or write an application | [`software/README.md`](software/README.md) |
| Run the motion tests on a computer, without a board | [`software/README.md`](software/README.md#workspaces) |
| Flash a board without its USB-C port | [`usb-serial-bridge`](software/firmware/crates/usb-serial-bridge/README.md) |

[mise](https://mise.jdx.dev) installs the tools and runs the commands, from anywhere in the repository:

```bash
mise install && mise run setup    # the tools, then Espressif's toolchain
mise run check                    # lint, tests, and schematic against BOM and PCB
mise run firmware:flash -- jog    # build an example and flash it over USB
mise tasks                        # the rest
```

## Status

The schematic, the bill of materials and the PCB describe the same parts and
nets. The board is routed: design-rule check reports 0 errors and 0 unconnected
items. The firmware builds, and the motion core has host tests.

Five bare Rev A.1 boards arrived from the first JLCPCB order. Differences to
watch when assembling those are in
[`hardware/README.md`](hardware/README.md#boards-from-the-first-pcb-order-rev-a1).
No board has been assembled, and nothing here has been run against a motor.
Rev B has not been fabricated.

## Limits

The board has no emergency stop. Disabling the drivers releases motor torque
but leaves the motor and output rails live, and nothing on the board is a
certified safety function; a machine that needs a stop button breaks the DC
input outside the board. The supply, current and USB limits are in
[Known risks and open items](hardware/DESIGN_NOTES.md#known-risks-and-open-items).

## License

The firmware in `software/` is dual-licensed under either
[Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT).

The hardware design in `hardware/` (schematic, PCB, bill of materials and the
scripts that generate them) is licensed under the
[CERN Open Hardware Licence Version 2 – Permissive](hardware/LICENSE)
(CERN-OHL-P-2.0).
