# Omnimotion — Universal ESP32-S3 Motion Controller, Rev B

Design notes for the 3-axis motion-control motherboard: one reusable board for
the self-playing chessboard, the zen garden, the line-art drawing machine and
whatever comes after them.

This is the deep dive. [`README.md`](README.md) has the board overview,
specifications, connector list, the files in this folder and how to rebuild
them. The KiCad project in [`kicad/`](kicad/) is the source of truth for the
design.

The board is built around a deliberate simplicity constraint: a hobbyist has to
be able to hand-solder it, source it from one distributor order, and reason
about it without a block diagram. Five IC part numbers, one FET part number,
one Schottky part number. ["Known risks and open items"](#known-risks-and-open-items) is the
honest accounting of what that constraint costs.

## Sheet index

| Sheet | Contents |
| --- | --- |
| 1 | Root sheet: title block and the eight sheets below |
| 2 | DC input protection: fuse, TVS, 2-pole e-stop, VMOTOR monitor |
| 3 | LMR33630 5 V buck, TPS2116 priority mux, AMS1117 3.3 V LDO |
| 4 | ESP32-S3-WROOM-1-N16R8, USB-C, reset, boot strap, UART0 console |
| 5 | Axis M0 TMC2209 channel, shared UART bus, ENN fail-safe chain, DIAG pull-downs |
| 6 | Axis M1 TMC2209 channel |
| 7 | Axis M2 TMC2209 channel |
| 8 | Six direct-GPIO endstops, J17 analogue input, OLED and I²C headers |
| 9 | Two low-side outputs, WS2812, rail LEDs, aux power, test points |

## The whole board in five IC part numbers

That is the headline of the whole design: seven IC packages from five part
numbers, plus the USBLC6-2 ESD array, which the BOM files as a diode (D9).

| Ref | Part | Job |
| --- | --- | --- |
| U1 U2 U3 | TMC2209-LA-T | The three axes |
| U4 | LMR33630ADDA | 5 V / 3 A buck off VMOTOR |
| U5 | TPS2116 | 2.5 A priority mux: buck wins, USB is the fallback |
| U6 | AMS1117-3.3 | 3.3 V linear regulator |
| U7 | ESP32-S3-WROOM-1-N16R8 | MCU |

Everything else is discretes: one TVS, the USBLC6-2, three SS36 Schottkys,
three AO3400A FETs, four LEDs, and passives. There is exactly one FET part
number and one Schottky part number on the whole board, which is the point.

## Datasheets used, and what each one changed

Every value in the schematic traces back to one of these documents. The
"verified" column lists what was actually checked, not just what was read.
The datasheets are the manufacturers' own and are linked rather than copied
into the repository. Note that littelfuse.com refuses non-browser downloads,
so the SMCJ26A has to be opened in a browser.

| Part | Datasheet | Verified |
| --- | --- | --- |
| ESP32-S3-WROOM-1 | <https://www.espressif.com/sites/default/files/documentation/esp32-s3-wroom-1_wroom-1u_datasheet_en.pdf> | Module pinout, which GPIOs the N16R8 octal PSRAM consumes, strapping-pin defaults, V_IL / V_IH, ADC1 channel map, antenna keepout |
| TMC2209 | <https://www.analog.com/media/en/technical-documentation/data-sheets/TMC2209_datasheet.pdf> | V_VS limits, standard application circuit (section 3.1), charge pump, 5VOUT loading, UART addressing, sense-resistor sizing, ENN polarity |
| LMR33630 | <https://www.ti.com/lit/ds/symlink/lmr33630.pdf> | Recommended component table, feedback divider, C_BOOT, EN/UVLO divider, input HF bypass, PGOOD, layout |
| TPS2116 | <https://www.ti.com/lit/ds/symlink/tps2116.pdf> | 6 V absolute maximum, 2.5 A, MODE pin for automatic priority, PR1 threshold against the 1.0 V internal reference, ST open-drain polarity |
| AMS1117 | <http://www.advanced-monolithic.com/pdf/ds1117.pdf> | Input/output capacitor requirements, tantalum recommendation, dropout, SOT-223 tab = V_OUT |
| USBLC6-2SC6 | <https://www.st.com/resource/en/datasheet/usblc6-2.pdf> | Pinout, working voltage, placement guidance |
| SMCJ26A | <https://www.littelfuse.com/assetdocs/tvs-diodes-smcj-datasheet?assetguid=37388813-0D6D-4329-969B-1AA8B7614AC1> | V_R 26 V, V_BR 28.9–31.9 V, and the 42.1 V clamp at I_PP 35.7 A that the driver margin has to live with |
| SS36 | <https://www.vishay.com/docs/88751/ss32.pdf> | 60 V / 3 A, V_F vs. I_F curve for the WS2812 feed and the output flyback energy |
| AO3400A | <http://www.aosmd.com/pdfs/datasheet/AO3400A.pdf> | 30 V V_DS, V_GS(th) 1.45 V max, R_DS(on) 31 mΩ at 4.5 V, SOT-23 dissipation |

### Absolute-maximum budget

| Node / device | Datasheet limit | Design value |
| --- | --- | --- |
| TMC2209 V_VS | 32 V absolute maximum | 24 V, no active OVP |
| TMC2209 recommended VS | 4.75–29 V | 12–24 V |
| TMC2209 V_VIO | 5.5 V absolute | 3.3 V |
| TMC2209 5VOUT load | 25 mA internal + external | ~0.15 mA divider |
| LMR33630 V_IN | 38 V absolute, 36 V recommended | 24 V |
| LMR33630 V_BOOT-SW | 5.5 V absolute | 100 nF 50 V from BOOT |
| AMS1117 V_IN | 15 V absolute | 4.7–5 V |
| AO3400A V_DS | 30 V | 24 V + SS36 clamp |
| AO3400A V_GS(th) | 1.45 V max | 3.3 V gate drive |
| TPS2116 VIN/VOUT | 6 V absolute, 2.5 A | 5 V / 2.5 A |
| SS36 | 60 V / 3 A | flyback + RGB feed |
| USBLC6-2SC6 | 5.25 V working | VBUS + D+/D− |
| ESP32-S3 GPIO | 3.3 V | 3.3 V only, no 5 V in |
| ESP32-S3 ADC1 | ~0–2.9 V calibrated | VMON 2.18 V at 24 V |

## Where the datasheets changed the plan

1. **TMC2209 V_VS absolute maximum is 32 V**, not "somewhere near 40 V". At
   24 V nominal that is 8 V of headroom, and a 26 V-standoff TVS clamps at
   42.1 V during a surge. The board carries no ideal-diode controller and no
   active overvoltage cut, and accepts that exposure instead. See
   ["Known risks"](#known-risks-and-open-items) — this is the single biggest
   thing the simplicity constraint costs. Run the board at 12–24 V from a
   bench supply or a decent brick, not off a long inductive feed.
2. **TMC2209 single-wire UART needs TX *and* RX.** The datasheet's arrangement
   is a 1 kΩ series resistor in the TX leg with RX tapped directly off the bus.
   That costs two GPIOs, not one: GPIO16 and GPIO47.
3. **GPIO35/36/37 are unusable on an N16R8** (in-package octal PSRAM) and
   GPIO33/34 are not bonded out on WROOM-1. None appear in the pin map.
4. **Three TMC2209 on one UART is explicitly supported** through MS1_AD0 /
   MS2_AD1 address straps, so no multiplexer is needed — but each device needs
   its own 10 k straps, which the original plan did not budget.
5. **VREF must be defined at reset.** `I_scale_analog` resets to 1, meaning the
   driver uses the analogue reference until firmware clears the bit. A
   33 k / 10 k divider off 5VOUT gives a safe ~0.82 A_RMS default instead of
   whatever a floating pin picks up.
6. **WS2812 input thresholds depend on the exact revision.** Older pixels
   want up to 0.7 × V_DD, more than the ESP32's 3.3 V. So the first pixel is
   on the board: D10, a WS2812B-V5 rated V_IH 2.7 V at 5 V, takes the 3.3 V
   data and re-drives it at its own supply (RGB_5V, one Schottky drop under
   5V_SYS) through R66 to J20. Any strip pixel then sees a near-5 V signal.
7. **A 2-pole e-stop needs no active circuitry.** Pole A pulls GPIO15 so
   firmware knows; pole B sits in the TMC2209 ENN return so the drivers
   release in copper. That replaced a controller, two power FETs, two signal
   FETs and a diode. See ["E-stop architecture"](#e-stop-architecture).
8. **The outputs are discrete FETs.** An AO3400A with a 1 k gate series and a
   10 k gate pull-down is a 1 A low-side switch for the cost of three
   passives, and it is the same FET as the ENN chain uses. The TBD62064AFG
   array it replaced was a whole extra part number for four channels nobody
   used.
9. **The barrel jack is a 3.5 A part** (Kycon KLDX-0202-AC, through-hole), so
   a 2.54 mm Phoenix MPT screw terminal (6 A) is fitted in parallel for the
   full three-motor load.
10. **The AMS1117 output capacitor is deliberately tantalum.** The loop wants
    some ESR and can ring on a pure MLCC.
11. **External inputs have no clamp diodes, and that is deliberate.** Every
    endstop, the e-stop sense line (R19, C25) and the J17 analogue input
    carries a 1 kΩ series resistor and a cap to ground, which is a strong ESD
    network in its own right: an 8 kV human-body strike carries only
    100 pF × 8 kV = 0.8 µC, which lifts a 100 nF node by 8 V, and the 1 kΩ
    holds peak current to a few amps for roughly 150 ns. The ESP32-S3's own
    pin clamps absorb that comfortably. E0 and E1 carry 10 nF 50 V instead (C48,
    C49, for fork sensors), which that charge would lift by 80 V, so there
    the pin clamp takes most of the strike through the 1 kΩ: the pin's own
    2 kV HBM rating (about 1.3 A through 1.5 kΩ) is reached at roughly 3 kV.
    Dedicated SOD-323 TVS clamps on these eight lines would cost about 1 EUR
    each, a disproportionate share of the BOM for protection the RC network
    largely already provides. What they would add is miswiring tolerance,
    which is covered in the known-risks section.
12. **Each endstop is a dry contact or an open-drain sensor, chosen in firmware**, and
    is either a limit or a homing reference, also chosen in firmware. Both
    idle high and pull low, so the hardware is the same either
    way. Pin 1 of J11–J16 is a 3V3 branch behind F2, a 0.1 A PPTC, so a
    pinched sensor cable cannot collapse the rail under the ESP32. Never feed
    a sensor from 5 V or 24 V, and do not wire a PNP output in.

### Endstops: switch or fork sensor

The six inputs are `3V3 / GND / SIG` connectors with a 1 kΩ series resistor, a
cap to ground and a 10 kΩ pull-up to 3.3 V, landing directly on an ESP32 GPIO.
That is the standard interface for either a dry contact or a 3-wire open-drain
sensor.

The cap sets how fast the input follows its sensor. A sensor pulls the node
low through the 1 kΩ, and only the 10 kΩ pulls it back up:

| Inputs | Cap | Assert (τ) | Release (τ) | For |
| --- | --- | --- | --- | --- |
| E2–E5 (J13–J16) | 100 nF 50 V (C50–C53) | 90 µs | 1 ms, 1.3 ms to V_IH | Switches: the slow release debounces them |
| E0, E1 (J11, J12) | 10 nF 50 V (C48, C49) | 9 µs | 0.1 ms, 0.13 ms to V_IH | Fork optical sensors and other fast pulses: a 1.4 ms pulse keeps 90 % of its length |

- **Switch.** Contact between pin 3 (SIG) and pin 2 (GND); pin 1 unused.
  Any input, but E2–E5 debounce it in copper.
- **Fork optical sensor** (slotted interrupter module). VCC on pin 1, GND on
  pin 2, open-collector OUT on pin 3, on E0 or E1. On a 100 nF 50 V input the
  release lags the beam by over a millisecond, which swallows a short pulse.

Two constraints decide whether a given sensor works:

| Constraint | Value | Why |
| --- | --- | --- |
| Supply | must run at 3.3 V | Pin 1 is 3V3, not 5 V |
| V_OL at 0.3 mA | ≤ 0.55 V | The 1 kΩ : 10 kΩ divider adds 0.30 V on top of V_OL, and the ESP32-S3 V_IL is 0.25 × V_DD = 0.825 V |

Going straight to a GPIO is what makes that 0.55 V budget possible: the
ESP32-S3's 0.825 V V_IL is a higher ceiling than most I²C expanders offer, and
the whole 0.55 V comes out of it after the divider takes its 0.30 V.

Decouple a powered sensor with 100 nF *at the sensor*, as its datasheet asks;
the board cannot do that for you down a metre of cable. F2's 0.1 A hold is the
ceiling for all six inputs together, so move it up a size if the sensors draw
more.

Nothing on the board distinguishes a limit from a homing datum; that is a
firmware role on the same wiring. Firmware can declare a connector a *reference*,
which is read and debounced as usual but never latches a fault, so the machine
may drive into it deliberately — a homing switch, or an index mark that a rotary
axis crosses every revolution. Declared as a limit instead, that same sensor
would stop the board on every turn. A rotary axis has no hard stop to push
against, so an index sensor on one of J11–J16 is the only way to home it: the
sensorless path needs something solid to detect.

## E-stop architecture

This is a hobby-grade motor stop, not an emergency-stop or certified safety
function.

J3 is a 4-pin screw terminal for a 2-pole normally-closed button:

| Pole | Wiring | Effect |
| --- | --- | --- |
| A | pins A1–A2, pulls `ESTOP_SENSE` (GPIO15) low through R19 (1 kΩ, with C25 and the R20 pull-up the same filter as an E2–E5 endstop) when closed | Firmware sees the button and latches `Fault::EStop` |
| B | pins B1–B2, in series with `ENN_RTN` | Breaks Q1's source return, so the shared TMC2209 ENN cannot be pulled low |

ENN is pulled up to 3V3 by R22, and a TMC2209 with ENN high floats its outputs.
So the drivers are disabled by default and can only be enabled when firmware
asserts `DRV_EN` (GPIO21, into Q1's gate) **and** pole B is closed. Opening the
button releases motor torque in copper, with no firmware involvement and no
dependency on the ESP32 still running. R21 is a mandatory 10 kΩ gate-to-source
pull-down on Q1, keeping it off while GPIO21 is high-impedance during reset,
boot or with an unprogrammed MCU.

What this deliberately does *not* do:

- **It does not cut the motor rail.** VMOTOR is permanently live to the
  TMC2209 VS pins and to the 24 V output; nothing switches it.
  If a solenoid, brake or electromagnet must drop mechanically
  when the button is pressed, fit a 3-pole button and break its supply with the
  third pole, or use an external contactor. Firmware turning Q3 off is not the
  same guarantee.
- **It does not brake.** Releasing ENN lets the motors coast. A loaded vertical
  axis will back-drive.
- **There is no independent watchdog**, redundant contactor, force-guided
  relay, certified diagnostic coverage or guaranteed panic-time cut. The ESP
  watchdog and the firmware fault supervisor are best effort.

If no button is fitted, both poles need wire links across J3. Without the pole-B
link the drivers never enable at all, which is the intended failure direction.

## Power budget

| Rail | Source | Capability | Committed load |
| --- | --- | --- | --- |
| VMOTOR | Input, 6.3 A replaceable fuse | Input-limited (barrel jack 3.5 A, screw terminal 6 A) | 3 × TMC2209 VS, 24 V output on J19, aux header J21 |
| 5V_BUCK | LMR33630, 400 kHz | 3 A | Feeds the mux on VIN1 (priority input) |
| 5V_SYS | TPS2116 mux of 5V_BUCK (priority) and 5V_USB | 2.5 A on bulk power; 500 mA total on USB only | 3V3 LDO, 5 V output on J18, WS2812 strip |
| 3V3 | AMS1117 | ~0.5 A usable (0.85 W at the tab) | ESP32-S3 (500 mA peak), 3 × VCC_IO, OLED, endstops (behind F2) |

The buck taps VMOTOR directly, downstream of F1 and D4, with no fuse or TVS of
its own. On 12–24 V the 2.5 A mux, not the 3 A buck, is the ceiling on 5V_SYS;
size any big 5 V load against 2.5 A and give a long LED strip its own supply.
Because the mux is a FET pair and not a diode-OR, 5V_SYS is a full 5.0 V on
either source, and the buck holds the rail whenever it is up rather than
whichever input happens to be higher.

When powered only from USB, keep to a conservative 500 mA total board budget:
do not run motors, the 5 V output, RGB loads or external peripherals. F3 is a
thermal PTC, not a precision 500 mA current limiter. USB-only also means no
VMOTOR, so the TMC2209s have no VS and will not answer over UART — the startup
survey reports that as three silent drivers, which is expected rather than a
fault.

An RGB strip longer than roughly 30 pixels at one third brightness must be
powered from its own supply, with only DATA and GND coming back to the board.

## Firmware-facing summary

| Signal | GPIO |
| --- | --- |
| STEP 0–2 | 4, 5, 6 |
| DIR 0–2 | 7, 8, 9 |
| DIAG 0–2 | 10, 11, 12 (100 k pull-downs R51–R53) |
| Endstops E0–E5 (J11–J16) | 38, 39, 40, 41, 13, 14 |
| `ESTOP_SENSE` | 15 |
| `DRV_EN` | 21 |
| TMC UART TX / RX | 16, 47 |
| I²C SDA / SCL | 17, 18 (400 kHz, OLED at 0x3C/0x3D) |
| OUT1 5 V (J18) / OUT2 24 V (J19) | 42, 2 (both PWM-capable) |
| VMON | 1 (ADC1_CH0, 100 k / 10 k off VMOTOR) |
| J17 analogue in | 3 (ADC1_CH2) |
| WS2812 DATA | 48 (via RMT): status pixel D10, then J20 |

Reserved: GPIO0 is the boot strap behind SW2, GPIO19/20 are USB, GPIO43/44 are
the debug UART on J5. **GPIO45 and GPIO46 are the only spare pins**, and both
are strapping pins, so anything hung on them must not drive them at reset.

TMC2209 UART addresses are 0–2 via the MS1/MS2 straps.

DIAG is a push-pull output, so the 100 k pull-downs (R51–R53, sheet 5) only
matter when a driver site is left empty: they keep that GPIO low instead of
floating into the fault supervisor. They stay fitted on a 2-axis build.
Firmware also enables the internal pull-down on each DIAG input, and the
internal pull-up on each endstop and on `ESTOP_SENSE`; the board's own 10 k
pull-ups set those levels, so the internal ones only add a weak parallel path.

Firmware drives the whole motion path: STEP/DIR, TMC UART, endstops, DIAG,
e-stop sense and driver enable. It homes either sensorlessly on StallGuard via
DIAG, or against a reference endstop on J11–J16, and it can run the step ISR and
the motion task on the second core so an application can have the first to
itself. At startup it surveys what is fitted: it reads VMON to report VMOTOR,
probes the OLED addresses, checks the e-stop, and asks each of the three UART
addresses for its `IOIN.version`.

Because VMOTOR is permanently live, that driver probe happens in a single pass
during construction rather than having to wait on a rail coming up. The I²C bus
carries nothing but the OLED header, so firmware hands the bus straight to the
application.

The status pixel D10 is driven by firmware: green fading in and out while
the board is up, blue blinking fast during an update, and a cyan double pulse
while the application reports a job running. OUT1, OUT2 and the strip on J20
are wired and waiting; they are the obvious next contributor tasks, not
missing hardware.

## Home-fab kit

Built so one stencil and a hot plate can do the whole board. Nothing smaller
than 0603. Cable-strain connectors — Phoenix screw terminals, the USB-C
hold-downs and every 2.54 mm header — stay through-board on purpose: a
yanked motor or endstop cable will lift an SMD pad. The headers are the
2.54 mm parts JLCPCB stocks: one line of 1×3 and one line of 1×4, and the
motor headers share the 1×4. They are unkeyed, so mark pin 1 on each motor
housing and never plug or unplug a motor with the board powered.

Resistor vocabulary, all 0603 except the 2512 sense parts:

| Value | Used for |
| --- | --- |
| 470 Ω | WS2812 data series: R49 into D10, R66 out to J20 |
| 1 kΩ | Endstop and e-stop sense RC series, UART TX, FET gate series |
| 4.7 kΩ | I²C pull-ups, PGOOD LED (R60) |
| 5.1 kΩ | USB-C CC (spec, do not substitute) |
| 10 kΩ | Most pull-ups/downs, VREF lower, ENN pull-up (R22), MS1/MS2 straps, VMOTOR monitor lower (R59) |
| 22 kΩ | 3V3 rail LED (R63) |
| 24.9 kΩ | LMR33630 FB lower (datasheet 5.0 V) |
| 33 kΩ | VREF top, mux PR1 lower |
| 47 kΩ | 5 V rail LED (R62) |
| 100 kΩ | Buck FB top, UVLO lower, mux PR1 top, VMOTOR monitor top (R58), DIAG pull-downs (R51–R53) |
| 470 kΩ | VMOTOR rail LED (R61) |
| 680 kΩ | LMR33630 UVLO top (~9.6 V start) |
| 0.11 Ω 2512 | TMC sense, keep this one |

Capacitor vocabulary:

| Value | Package | Used for |
| --- | --- | --- |
| 10 nF 50 V | 0603 | E0/E1 endstop RC only (C48, C49) |
| 22 nF 50 V | 0603 | TMC charge pump only |
| 100 nF 50 V | 0603 | Decoupling, E2–E5 endstop and e-stop sense RC, C_BOOT |
| 220 nF 50 V | 0603 | LMR33630 high-frequency input bypass |
| 1 µF 50 V | 0603 | LMR33630 VCC bypass |
| 4.7 µF 50 V | 1210 | TMC2209 5VOUT bypass (1210 so it keeps ≥ 2.2 µF at 5 V) |
| 10 µF 25 V | 0603 | 5 V / 3V3 / EN / USB |
| 10 µF 50 V | 1210 | VMOTOR / VS ceramics |
| 22 µF 16 V | 1210 | Buck output, 5V_SYS bulk, RGB reservoir |
| 22 µF 16 V tant | 3528 (B case) | AMS1117 output only |
| 220 µF 50 V | SMD can | Input bulk and each TMC VS |

Buck FB is 100 k / 24.9 k → 5.02 V (LMR33630 table). UVLO is 680 k / 100 k →
~9.6 V start. The VMOTOR monitor is 100 k / 10 k → 2.18 V at 24 V, inside
ADC1's range on the 11 dB attenuator. Mux handover is 100 k / 33 k → 4.03 V
against the TPS2116's 1.0 V reference, so the board only falls back to USB once
the buck has genuinely collapsed rather than merely sagged. It must not go much
lower: the AMS1117 drops about 1 V, so a handover near 3.3 V (a 43 k lower leg)
would let 3V3 fall below the ESP32-S3 brownout level before USB takes over.

## PCB layout in KiCad

A hobby 4-layer board. Copy the datasheet layouts for the buck and the three
TMC2209s, keep the ground plane intact, and do not get clever with the antenna.
These notes are the placement and routing constraints. `check_kicad.py`
confirms the PCB carries the schematic's parts, footprints and pad nets.

### Before you place anything

- Use the manufacturer footprint for every IC, not a generic QFN / SOT-583.
  C44 and D9 are the exception that fits: they use the KiCad hand-soldering
  land (longer pads, same body). The other chip parts are placed too close
  together for that land, so they stay on the nominal footprint.
- AMS1117 SOT-223 tab is **VOUT**, not ground. The copper pour under it is a
  3V3 pour.
- L1 is a 12.75 × 12.75 mm shielded inductor with 4.0 mm wide, 3.0 mm deep
  terminals, measured on the fitted part. KiCad has no footprint for it; the
  project's `Omnimotion.pretty/L_Bourns_SRP1265A` gives it 4.4 × 3.8 mm
  hand-solder lands (0.6 mm toe outside the body). The F.Cu keepout under it
  matches the body, 12.8 mm square.
- Hand soldering: past the outer end of each passive's pads, keep 2 mm clear
  before any IC or inductor body. That is where the iron goes. Next to a chip,
  a passive therefore lies parallel to the chip's edge, not pointing at it.
  The sense resistors sit 1.5 mm further from their driver than the minimum,
  so their joints can take a lot of heat without reaching the QFN.

### Stackup

| Layer | Use |
| --- | --- |
| L1 | Parts and signals + GND fill. Many top-side GND pads join GND through this fill alone. |
| L2 | Solid GND. Do not cut it for traces. |
| L3 | Power: VMOTOR, 5V_SYS, 3V3 |
| L4 | Signals + GND fill |

1.6 mm FR-4, 1 oz outer / 1 oz inner, ENIG (QFN pads and the module).
Plated M3 holes MH1–MH4 are tied to GND. MH3 and MH4 sit on the antenna
edge, about 33 mm either side of the antenna; prefer nylon hardware there
if the chassis is metal. MH1 and MH2, on the motor edge, provide the chassis
connections for the motor-cable EMI return.

### Zoning — place in this order

1. **U7 + J4.** The module's antenna hangs past the board edge: the footprint's
   courtyard runs from the edge out to 21 mm beyond it, and the antenna area
   marked on Espressif's land pattern starts at that edge. Nothing on the
   board sits under the antenna. The 15 mm clearance Espressif asks for is
   therefore off the board, in the enclosure: no metal (motors, heatsinks,
   connectors, chassis hardware, cable harnesses) within 15 mm of the antenna.
   Pulling that clearance back onto the board would cover the module's own
   pads, which end 1 mm short of the edge.
   Each edge has one job: motor connectors on the top edge, power input and
   USB on the right, every other connector on the left, and the antenna
   alone on the bottom. Keep cable harnesses off the bottom edge.
2. **U1–U3 + J8–J10.** Drivers along the motor-connector edge, ≥ 15 mm
   between exposed pads. L1 and the three TMC2209s sit on the far side of
   the board from the antenna.
3. **J1 / J2 / F1 / D4 / C36–C39.** Short, fat 6 A path. Barrel jack and screw
   terminal in parallel.
4. **U4 + L1.** Away from the antenna and away from the VMON divider.
5. **The VMON divider (R58/R59) and J17's RC.** Keep them off the buck SW node
   and off motor traces; they feed a 12-bit ADC.
6. Everything else fills in. J3 on an edge, not buried.

### Must-follow (the board fails if you skip these)

**TMC2209 (each of U1–U3)**

- Solder the exposed pad. ≥ 16 thermal vias, 0.3 mm drill / 0.6 mm pad,
  into L2 and L4. ≥ 400 mm² of L2 copper per driver.
- Within 3 mm of the package: 22 nF 50 V CPO–CPI, 100 nF 50 V VCP–VS,
  4.7 µF 50 V 5VOUT, 100 nF 50 V VCC_IO, both 0.11 Ω sense resistors.
- 220 µF 50 V SMD electrolytic within 10 mm of the VS pins. This is the
  capacitor that survives motor recirculation. Same can as the input bulk.
- Motor traces ≥ 1.5 mm on 1 oz, routed as tight A+/A− and B+/B− pairs,
  kept off L2 so return current does not cut the plane. Two exceptions, both
  forced by the space around them. The last 3 mm to the connector: A1 and A2
  cross there, and the A1 hop to L1, between R2's ground pad and the header,
  is 1.0 mm wide, like A2's final stretch. And the fan-out at the driver:
  every phase segment sits within 3 mm of a TMC2209 pad, and the pad pitch
  leaves no room for 1.5 mm, so each one is widened to the most the clearance
  to the neighbouring pad, via or trace allows. The narrowest there is
  0.3 mm.
- Sense-resistor grounds go back to **that** driver's EP, not through
  the motor-connector return.

**LMR33630 (copy the TI layout)**

- C_IN on the same side as the IC. VIN–PGND loop < 4 mm².
- SW node kept small. No top-layer copper under L1: its keepout covers F.Cu
  only, so the L2 ground plane stays solid under the inductor.
- C33 (220 nF 50 V) is the VIN high-frequency bypass, right at the VIN pins.
  C32 (100 nF 50 V) is C_BOOT, from BOOT to SW. Same part as every other
  100 nF.
- Exposed pad to L2 with ≥ 9 thermal vias. EP is AGND and the heatsink.

**ESP32-S3-WROOM-1 + USB**

- C57/C60 within 3 mm of module pin 2.
- USB D+/D− as a 90 Ω pair, < 40 mm, referenced to L2: 0.25 mm traces
  with a 0.205 mm gap on L1, and the GND pours held 0.5 mm back (a
  `.kicad_dru` rule) so the pair is not loaded by coplanar ground. The
  module's pin order makes D− cross D+ once: D− hops to L4 through two
  vias right at D9, which is harmless at 12 Mbit/s full speed. Avoid any
  other vias. TP7/TP8 touch the outside of the pair instead of splitting it.
  Lengths: D+ 24.6 mm, D− 26.5 mm plus two 1.6 mm via barrels, about 5 mm
  or 30 ps of skew. Full speed tolerates nanoseconds, so it isn't tuned.
  USBLC6-2 within 5 mm of J4; D+/D− go straight through, no stubs.
- Solder the USB4105 shell tabs. The shield is the mechanical
  anchor. The receptacle is top-mount: its front must reach the board edge,
  or the plug overmold hits the PCB before it seats. JP1 ties shield to GND.
- GPIO33/34 are not bonded out. GPIO35/36/37 are octal PSRAM. None of
  them get a trace.

**Discretes on the power path**

- D4 is both the surge clamp and the reverse-polarity crowbar. Give it a short,
  wide path to the input pins and to GND — it has to be able to blow F1.
- U5 carries the whole 5 V load through an 8-pin SOT-583 the size of a grain of rice.
  Its thermal path is the copper on VIN1/VIN2/VOUT, so pour those three nets
  rather than routing them as traces.
- Q1 is the ENN chain FET. Its source goes to `ENN_RTN`, which leaves the board
  at J3 pins B1–B2. That trace is a signal, but breaking it is what stops the
  motors, so route it as a deliberate pair to the connector rather than
  incidentally.
- Q2/Q3 are SOT-23 at up to 1 A. Give each drain and source pad as much copper
  as the footprint allows and keep the gate pull-downs at the FET.
- Keep D1/D2 (the output flybacks) at their connectors. With the TBD62064 gone
  they are the only clamp on either channel.
- AMS1117: ≥ 300 mm² of 3V3 copper on the tab. C44 (tantalum) close to
  VOUT. A pure MLCC there can make the LDO sing.

**Connectors and analogue**

- Put R35–R40 and R41 hard against their connectors rather than near the MCU.
  With no clamp diodes fitted, the series resistor is the only thing between
  an external wire and a GPIO, so the unprotected trace ahead of it should be
  as short as the layout allows. R19 (e-stop sense) sits on the first free
  stretch of J3 pin A2's trace, which runs under the terminal block body, and
  just ahead of C25 and R20.
- Endstop pin 1 is the F2 branch, not the raw rail. Silk must say
  `3V3 / GND / SIG` so nobody wires a PNP or 24 V sensor into it.
- Keep F2 and C55 next to the endstop connector block, not back at the LDO.
- J8–J10 silk: `A+ A− B+ B−`. A cross-coil swap makes the motor buzz.
- J3 silk: `E-STOP  A: sense  B: ENN — link both if unused`. Getting the two
  pairs swapped is the one wiring mistake that leaves the board looking dead.
- R49 (WS2812 series) stays at the MCU end. D10 sits on the way to J20 with
  R66 at its output, and D3 in the strip's 5 V feed near J20.

### Trace widths (1 oz, good enough)

| Net | Width |
| --- | --- |
| Motor phases | ≥ 1.5 mm |
| VMOTOR | ≥ 2 mm or a pour |
| 5V_SYS | ≥ 1 mm |
| 3V3 | ≥ 0.6 mm |
| USB D+/D− | 90 Ω differential |
| STEP / DIR / UART / I²C | 0.25 mm is fine |

Stitch the L1 and L4 GND fills to L2 with vias around the board edge and around
each driver. Power vias: several 0.3 mm rather than one heroic via.

Every pour joins through-hole pads with thermal spokes, so connectors and
terminals solder without a heat sink fight: 0.5 mm on GND, 0.8 mm on power
pours. On the L1 and L4 GND fills, two-pad SMD passives get the same 0.5 mm
spokes, so an iron can bring each joint up to temperature. The following
join solid, because they carry current or heat:
- ICs and their exposed pads;
- the big diodes D1–D4;
- the 6 A input path: F1 and C36–C39;
- the buck power-stage caps C27–C30 and C33–C35;
- the axis bulk caps C1, C9 and C17.

SMD pads in the power pours join solid. J2's small DC_IN island, the
mounting holes and the exposed-pad thermal vias also stay solid. No via sits
in an SMD pad.

### After routing, before Gerbers

- DRC against the fab's real constraints, not KiCad defaults.
- Walk L2: it should still be a plane under the TMC2209s and the buck,
  not Swiss cheese.
- Confirm L1, U7 and USB4105 against the chosen supplier's land pattern.
- Probe pads TP1–TP15 stay reachable with a 2 mm keepout.
- Bring-up order is the assembly guide's: power rails with no ICs, then buck,
  then LDO, then ESP32, then one driver.

## Known risks and open items

- **No overvoltage protection on the motor rail.** This is the headline risk of
  the whole design. TMC2209 V_VS abs max is 32 V; D4 (SMCJ26A) does not conduct
  meaningfully until 28.9 V and clamps at 42.1 V at full surge current, so a
  fast input transient or motor-regeneration event can exceed both the drivers'
  32 V limit and the buck's 38 V limit before the TVS contains it. Nothing on
  the board opens the rail to prevent that.
  Mitigate by supply choice: a bench supply or a quality 24 V brick on a short
  lead is fine, a long inductive feed or a shared supply with contactors is
  not. If your application needs that, put surge suppression upstream.
- **Reverse polarity blows F1** rather than being blocked: D4 crowbars the
  input. F1 is a replaceable cartridge, so the cost is a fuse, but feed the
  board 12–24 V and nothing else.
- **The buck shares the input protection.** F1 and D4 are all that stand
  between a 24 V transient and the LMR33630's 38 V absolute maximum; the buck
  branch has no fuse or TVS of its own.
- **F1 is fast-acting, and inrush is the reason to watch it.** The 154-series
  OMNI-BLOK has no 6 A part and offers no time-lag option above 5 A, so F1 is a
  6.3 A fast-acting cartridge with a 9.17 A²s melting I²t. Charging the 1.1 mF
  of VMOTOR bulk from 24 V costs roughly 3 A²s at 100 mΩ of source-plus-ESR,
  and closer to 7 A²s on a stiff supply with short leads. That is adequate but
  not generous, and fuses age with repeated pulses near their melting I²t.
  Cold-start the finished board a dozen times before trusting it. The escape
  hatch is cheap: the holder accepts any Nano2, so a 6.3 A Slo-Blo
  (045406.3MR, 75 A²s) is a fuse swap rather than a board change and gives up
  no current rating.
- **USB inrush is not compliance-qualified.** C41 and C63 (10 µF 25 V each)
  put about 20 µF nominal directly on 5V_USB, before the mux output
  capacitance is considered.
  F3 is a thermal fuse, not controlled inrush limiting. Treat USB as a
  development-power fallback with a 500 mA total budget, no motors and no
  output loads, unless this is measured against the intended host or an
  inrush limiter is added.
- **The e-stop does not de-energise the 24 V output.** Covered in
  ["E-stop architecture"](#e-stop-architecture); worth repeating because it is
  the most likely thing for a builder to assume wrongly.
- **Thermal, TMC2209.** The main heat path runs from each exposed pad through
  at least 16 thermal vias into the solid inner ground plane. Above about
  1.2 A RMS per axis, add the optional top-mounted heatsinks HS1–HS3 listed
  at the end of the BOM as supplemental cooling.
- **Motor current and heat.** The fitted shunts are Yageo RL2512FK-070R11L,
  0.11 Ω, 1 %, 2512, 1 W. The continuous board rating is 1.4 A RMS per axis,
  contingent on validating driver temperature with all required thermal vias,
  copper, enclosure, airflow and ambient conditions.
- **The rail LEDs are approximate indicators.** D5 ("5 V rail bad") runs off
  5V_BUCK itself, so it lights only while the buck is up but out of regulation
  (start-up, overload, PGOOD fault); a buck with no input or a dead output
  leaves it dark. Feeding it from 5V_SYS would make it useful with USB attached
  but leaves its state undefined when VMOTOR is absent, so that is a design
  decision still to make. The three green LEDs run at indicator level,
  about 50 µA each (R61 470 k, R62 47 k, R63 22 k); at 2 mA and then 0.2 mA
  they were still too bright. D5 runs about 0.7 mA through R60 (4.7 k), and
  only in a fault. D8 (3V3) has under 1.5 V across R63, so its brightness
  follows the LED's V_F spread more than the others; drop R63 to 10 k if it
  reads dim next to D7. D6 runs at half that current on a 12 V supply.
- **AMS1117 headroom.** 0.85 W worst case in a SOT-223. If a future project
  adds 3.3 V peripherals, replace it with a small buck rather than pushing the
  LDO.
- **Two spare GPIOs, both strapping pins.** GPIO45 and GPIO46 are all that is
  left, so there is no expansion headroom to speak of; a project needing more
  I/O wants an I²C expander on J7 rather than a board respin.
- **Output flybacks are the only clamp.** The AO3400A is a 30 V part driving a
  24 V rail, so D1/D2 are load-bearing, not optional. Do not fit an inductive
  load without one.
- **No clamp diodes on the external inputs.** The 1 kΩ and 100 nF 50 V on E2–E5,
  the e-stop sense line and J17 handle ESD well; E0 and E1, with 10 nF 50 V for
  fast sensors, rely mostly on the 1 kΩ and the pin's own clamp and are good
  for about 3 kV rather than 8 kV, so keep their sensors on short cables
  inside the machine. Nothing clamps a sustained wrong voltage. 5 V into SIG is harmless, because the 1 kΩ holds injection into the
  ESP32's pin diode to about 1 mA. 24 V pushes roughly 20 mA into that same
  diode, which is at the absolute-maximum per-pin injection and will take the
  GPIO with it — and the module is soldered down, so that means replacing the
  whole WROOM. Silk the connectors clearly and never wire a PNP sensor or an
  externally powered output into SIG.
- **No current sensing on the outputs.** J21 can carry a shunt amplifier into
  GPIO3 if it becomes necessary.
- **No board has been assembled yet.** The first PCB order was made from an
  earlier layout (100 nF on C55/C56 in its BOM, no R65, the RGB and AUX POWER
  labels swapped, the L1 keepout on every layer); `README.md` says how to
  assemble those. Before ordering again: confirm the buck inductor footprint
  against the part you bought, and check the Gerbers in the fab's own DFM
  viewer.
