# Omnimotion Lite, Rev A

A smaller, cheaper Omnimotion: two stepper axes, one addressable RGB strip, WiFi and
a microSD slot. 64 × 57 mm, 4 layers, all parts on top. Routed, not fabricated yet.

Every block it keeps uses the same circuit and the same GPIOs as [Omnimotion Rev B](../omnimotion/README.md).

![Omnimotion Lite, top view of the PCB](generated/omnimotion-lite_pcb_top.jpg)

## Connectors

| Ref | Function |
| --- | --- |
| J1 | 12–24 V DC input |
| J2 / J3 | Stepper motors M0 / M1 |
| J4 | RGB strip, 3-pin 2.54 mm header: GND, DATA, 5V (behind the D5 status pixel, as on Rev B) |
| J5 | USB-C: data, and powers the 3.3 V logic (ESP32, microSD) for bench tests; motors and RGB need 12-24 V |
| J6 | microSD card |

## Differences from Rev B

- Removed: third axis, endstops, analogue input, OUT1 and OUT2, I²C headers, aux
  power terminal, barrel jack, the USB power multiplexer (two diodes, D6 and D7, instead), buttons.
- The microSD slot takes the GPIOs of endstops E0–E3.
- ESP32-S3-WROOM-1-N8: 8 MB flash, no PSRAM.

The firmware builds for it with the `lite` feature:
[Omnimotion Lite](../../../software/README.md#omnimotion-lite).

| microSD signal | GPIO |
| --- | --- |
| MISO | 38 |
| SCK | 39 |
| MOSI | 40 |
| CS | 41 |
