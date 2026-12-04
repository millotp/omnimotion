#!/usr/bin/env python3
"""Build the section-by-section assembly and bring-up guide.

The parts of each section come from the schematic generator (through
gen_bom.py), so every placed part is listed exactly once: the script stops if
a part is in no section or in two. The bring-up order is the one on schematic
sheet 9: rails before ICs, the MCU before any driver, one driver before three.
Each section also gets a top view of the board, drawn from kicad/omnimotion.kicad_pcb in
black and white: only the outline and pads of that section's parts, no traces. Section 0
holds the six parts that need a hot plate (U1, U2, U4, U5-U7); every other section lists
its parts in the order they are soldered.

Run:  python3 scripts/gen_assembly_guide.py
"""
import html
import math
import os
import re
import shutil
import subprocess
from datetime import date

import gen_bom as b
import gen_schematic as g
import kicadlib as k

HW = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_HTML = os.path.join(HW, "generated", "omnimotion_assembly_guide.html")
OUT_PDF = os.path.join(HW, "generated", "omnimotion_assembly_guide.pdf")
CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"

POWER_RULES = [
    "Power off before every solder or rework. Check for shorts with the "
    "multimeter before each first power-up of a section.",
    "Power from a bench supply with its current limit set, 0.3 A to start. "
    "Use 12 V for every test in this guide.",
    "Never connect or disconnect a motor while powered. The motor headers are "
    "unkeyed: mark pin 1 on the board and on each housing.",
    "Fuse F1 goes in only in section 1, after the short check.",
    "Section 0 first: the six hot plate parts, all in one reflow, before any "
    "iron work.",
    "In every other section, solder the parts in the order of the table: "
    "parts with hidden or crowded pads first (L1 before the capacitors "
    "around it), then low parts before tall ones, connectors last.",
]

TOOLS = [
    "Soldering iron with a fine tip, flux, tweezers, magnifier.",
    "Hot plate, solder paste (HXP-602, Sn64.7 Bi35 Ag0.3, melts at 172 °C) "
    "for section 0: U1, U2, U4, U5, U6, U7. Their pads cannot be reached "
    "with an iron. A thermocouple or IR thermometer to read the board "
    "temperature.",
    "Multimeter (continuity, DC volts, resistance). Oscilloscope for the buck "
    "check in section 2.",
    "Bench supply with a current limit, 12 V.",
    "Data-capable USB-C cable, and a computer with the ESP toolchain "
    "(software/README.md).",
    "Printed footprint sheet (generated/omnimotion_footprints.pdf) for pin 1 "
    "and polarity of each part.",
]

def E(spec):
    """'R4-R6 C9' -> ['R4', 'R5', 'R6', 'C9']"""
    out = []
    for tok in spec.split():
        m = re.fullmatch(r"([A-Z]+)(\d+)-([A-Z]+)(\d+)", tok)
        if m:
            assert m[1] == m[3], tok
            out += ["%s%d" % (m[1], i) for i in range(int(m[2]), int(m[4]) + 1)]
        else:
            out.append(tok)
    return out


# Parts that cannot be soldered with an iron: exposed pads or hidden pads.
HOT_PLATE = "U1 U2 U4 U5 U6 U7"

# Each section: steps (parts in the order they are soldered, with how), the
# bare test pads it probes, what must work first, tests and stop conditions.
# steps = [(refs, how), ...]. Every placed part is in exactly one step of one
# section; the script stops otherwise.
SECTIONS = [
    dict(
        title="Hot plate parts first",
        tps="",
        needs="Nothing. Read this page before the first iron touch.",
        side=[
            "<b>Do this before anything else.</b> These six parts have pads "
            "an iron cannot reach, and once the terminals, cans and headers "
            "are on, the board no longer lies flat on a hot plate. Paste "
            "all six, place them, reflow <b>once</b>, let the board cool, "
            "then inspect with a magnifier. Everything else is soldered "
            "with the iron, section by section.",
        ],
        intro=[
            "<b>Paste HXP-602: Sn64.7 Bi35 Ag0.3, lead-free, melts at "
            "172 &deg;C.</b>"
            "<ol class=\"plain\">"
            "<li>Syringe at room temperature. A small dot on each pad, and a "
            "thin layer on the exposed pads of U1 and U5-U7. Too much paste "
            "bridges the fine-pitch pins.</li>"
            "<li>Board flat and centred on the cold plate. Place the six "
            "parts.</li>"
            "<li>Heat the board to about 120 &deg;C and hold about a minute, "
            "to dry the flux.</li>"
            "<li>Raise it to <b>180 to 190 &deg;C at the board</b>, never "
            "above 200 &deg;C. Measure on the copper with a thermocouple or "
            "an IR thermometer: the plate dial reads higher. The paste "
            "turns shiny and the parts settle flat.</li>"
            "<li>Hold about 30 s after every joint is shiny, slide the board "
            "off with a spatula, and let it cool untouched. Do not nudge a "
            "part while it is molten.</li>"
            "<li>A tilted part or a dull joint: reflow once more before you "
            "use the iron.</li></ol>"
            "The alloy and melting point come from seller listings; I found "
            "no reflow profile, so the syringe label wins. The preheat and "
            "the 180 to 190 &deg;C target are general practice for a "
            "low-temperature paste. <b>Later iron work:</b> do not touch "
            "these six up with leaded solder, because bismuth and lead "
            "together melt near 100 &deg;C and the joint goes brittle. Redo "
            "a bad joint with the same paste, and be quick when you "
            "iron-solder next to one of the six.",
        ],
        steps=[
            ("U1", "Pin 1 (dot) next to the GND pad at the end of the VIN, "
                   "EN, PG column. <b>The exposed pad is AGND and must be "
                   "soldered.</b> Its holes are plugged, so only paste and "
                   "heat reach it. Without it TP2 sits near 0.7 V and the "
                   "supply draws under 1 mA."),
            ("U2", "0.5 mm pitch. Pin 1 as on the footprints sheet. "
                   "Little paste."),
            ("U5 U6 U7", "Pin 1 dot as on the footprints sheet. Thin layer "
                         "of paste on the exposed pad (ground). The chip "
                         "must sit flat."),
            ("U4", "The antenna end overhangs the board edge. Paste on "
                   "every edge pad and on the ground pad."),
        ],
        test=[
            "Before: check the PCB, pads clean, no scratches in the copper, "
            "no damaged mask.",
            "Before: lay out the parts and check each BOM line (quantity, "
            "value, package) against generated/omnimotion_BOM.csv.",
            "After the reflow, with a magnifier: every part sits flat, no "
            "tilt, no bridges between pins, the solder is shiny. Look at "
            "U1, U2, U5-U7 pin by pin and at the edge pads of U4.",
            "Power off, nothing connected: U1 pin 1 (PGND) to board GND reads "
            "about <b>0 &Omega;</b>.",
        ],
        stop=["A damaged pad. Stop and check with the designer before "
              "soldering the parts that use it.",
              "A part that sits tilted or floats on its pads. A tilted U1 or "
              "U5-U7 means the exposed pad did not wet: lift the part, clean "
              "the pads, and redo it."],
    ),
    dict(
        title="Input power (VMOTOR)",
        tps="TP1 TP5 TP6",
        needs="Section 0.",
        steps=[
            ("R2 R3 R59 C4 C6", "Small parts first. R2 and R3 are the VMOTOR "
                                "divider. These pads sit 1 to 1.5 mm from "
                                "the ESP32 module: use a fine tip."),
            ("D7", "Green LED. Anode toward R59, cathode to GND."),
            ("C3", "Ceramic, no polarity."),
            ("D1", "SMCJ26A. Band (cathode) toward VMOTOR, the J1/J2 side. "
                   "Fit it before the cans, which are close to it."),
            ("F1", "Fuse holder only. Leave the 6.3 A fuse out until test 2."),
            ("C1 C2", "220 µF cans, the tallest SMD parts. + mark toward "
                      "VMOTOR."),
            ("J2 J1", "Through-hole, last. Seat each flat on the board "
                      "before soldering."),
        ],
        test=[
            "Power off. Multimeter from VMOTOR (TP1) to GND (TP5): high "
            "resistance, rising as C1 and C2 charge. Not near <b>0 Ω</b>.",
            "Insert the 6.3 A fuse F1.",
            "Bench supply 12 V, current limit 0.3 A, into J2 (observe the + and "
            "− marks).",
            "TP1 reads within <b>0.1 V</b> of the supply voltage.",
            "D7 (green) lights.",
            "Supply current stays in the <b>low milliamps</b>. Only D7 and the "
            "R2/R3 divider draw current.",
            "VMON (junction of R2 and R3; probe the R3 pad) reads about "
            "<b>1.1 V at 12 V</b> (2.18 V at 24 V).",
            "Power off. D1, C1 and F1 are cool.",
        ],
        stop=["Current limit reached, or the fuse opens (check for a short "
              "before replacing it).",
              "TP1 well below the supply voltage.",
              "D1 or the bulk caps get warm."],
    ),
    dict(
        title="5 V buck converter",
        tps="TP2",
        needs="Sections 0 and 1.",
        steps=[
            ("L1", "8.2 µH, no polarity. <b>First, before any capacitor.</b> "
                   "Its pads are 0.7 mm from C10 and C11 and 1 mm from "
                   "C12-C14, so they are hard to reach once those are on. "
                   "Flux, a wide tip, and heat each terminal until a fillet "
                   "shows."),
            ("R4 R5 R6 R7 R8 R9", "Small parts. R4 and R5 set the UVLO, R6 "
                                  "and R7 the output voltage. Check the "
                                  "values."),
            ("C9 C10 C11 C16", "Ceramics, no polarity. C10 (VCC) and C11 "
                               "(BOOT) sit right at U1."),
            ("D4", "Red LED. Cathode toward U1 (PGOOD pin), anode toward R9."),
            ("C7 C8", "1210, 50 V, no polarity."),
            ("C12 C13 C14 C15", "1210, the buck output. No polarity."),
        ],
        test=[
            "Power off. VMOTOR to GND: still high resistance, no short from U1, "
            "C7 or C8. U1 pin 1 (PGND) to board GND: about 0 &Omega;.",
            "12 V, current limit 0.3 A, no load on 5V_BUCK. TP2 reads "
            "<b>5.0 V within 2 %</b> (4.90-5.10 V).",
            "D4 (red) is <b>off</b> once the buck has started.",
            "Scope on TP2 with a short ground lead: ripple is visible, but "
            "there is <b>no sustained ringing</b> on the switching edges. The "
            "design asks for this before any driver is fitted.",
            "After 2 minutes: U1 and L1 are no more than warm.",
            "Power off.",
        ],
        stop=["TP2 outside 4.90-5.10 V.",
              "TP2 stuck near 0.7 V with the supply under 1 mA: the "
              "exposed pad of U1 is not soldered. Redo U1 (section 0).",
              "D4 stays lit.",
              "Sustained ringing on TP2, or U1 hot to touch."],
    ),
    dict(
        title="5 V priority mux, USB power and 3.3 V regulator",
        tps="TP3 TP4 TP15",
        needs="Section 2.",
        steps=[
            ("U3", "AMS1117-3.3, SOT-223. <b>First:</b> C20, C21 and C22 are "
                   "within 0.8 mm of its pads. The tab is 3V3: its copper "
                   "pour must be there. Flux, tack one pin, then the tab."),
            ("F2", "PPTC 1206, no polarity. Fit it before C30, next to it."),
            ("R10 R11 R12 R18 R19 R60 R61 JP1", "Small parts. JP1 is a 0 Ω "
                                                "link."),
            ("C17 C19 C20 C21 C23 C30", "Ceramics, no polarity."),
            ("C18", "1210, no polarity. It is 0.35 mm from C19 and U2."),
            ("D8 D9", "Green LEDs. Anode toward R60 and R61."),
            ("C22", "Tantalum: the + end (marked) to the +3V3 pad."),
            ("J4", "USB-C, last. Its tabs are through-board joints. The "
                   "front lip sits flush with the board edge."),
        ],
        test=[
            "12 V on J2, USB unplugged. TP3 (5V_SYS) reads <b>5.0 V</b>.",
            "TP4 (+3V3) reads <b>3.3 V</b>.",
            "D8 and D9 are lit.",
            "Unplug the supply. Plug the USB cable into J4. TP3 still reads "
            "5.0 V, and TP15 (mux ST output) goes <b>LOW</b>: the mux reports "
            "it is running on USB.",
            "Unplug USB. Power off.",
        ],
        stop=["TP3 or TP4 not at its value.",
              "TP15 stays high on USB.",
              "U2 or U3 hot to touch."],
    ),
    dict(
        title="ESP32-S3 module, USB data, boot and reset, headers",
        tps="TP7 TP8 TP11 TP12",
        needs="Section 3 (3V3 and USB power working).",
        steps=[
            ("R16 R17 R38 R39", "Small parts. The module is already on the "
                                "board, 1 to 2 mm away: use a fine tip."),
            ("C24 C25 C26 C27 C28 C29", "Ceramics, no polarity."),
            ("D5", "USBLC6-2, SOT-23-6, next to J4. Check the pin 1 mark on "
                   "the footprints sheet."),
            ("SW1 SW2", "SW1 is RESET, SW2 is BOOT."),
            ("J5 J6 J7", "4-pin pieces snapped from the 40-pin strip, last. "
                         "The 3-pin pieces for J11-J17 are section 6."),
        ],
        test=[
            "Power off. Magnifier check: no bridges on U4, D5, SW1 or SW2. "
            "Resistance from TP4 (3V3) to TP5 (GND) is not near <b>0 Ω</b>.",
            "USB-C cable only, to the computer (no barrel). TP4 reads 3.3 V.",
            "In a terminal: <code>espflash board-info --port "
            "/dev/cu.usbmodemXXXX</code>. Expect ESP32-S3, 16 MB flash, 8 MB "
            "PSRAM. This tests the module, the USB data lines and the boot "
            "strap together.",
            "Hold SW2 (BOOT), tap SW1 (RESET), release SW2. board-info still "
            "answers.",
            "Flash the check example (commands below). Its report appears in "
            "the terminal. At this stage: the power line warns 'USB only' on "
            "USB alone, or shows the bulk voltage on the barrel supply. The "
            "e-stop line fails (section 5 not fitted). No endstop reads "
            "'held low'. The drivers read 'silent' or 'not checked'.",
            "Optional: test J5 through the USB serial bridge "
            "(crates/usb-serial-bridge/README.md).",
        ],
        commands=[
            "cd software/firmware",
            "source ~/export-esp.sh",
            "export OMNIMOTION_WIFI_SSID='network'",
            "export OMNIMOTION_WIFI_PASSWORD='password'",
            "export OMNIMOTION_OTA_TOKEN='change-me'",
            "cargo run --release --example check",
        ],
        stop=["board-info cannot connect: check the BOOT and RESET buttons, then "
              "inspect the pads of U4 and D5.",
              "U4 or U1 hot to touch.",
              "Any power, 3V3 or USB line in the report that fails."],
    ),
    dict(
        title="Emergency stop and driver enable",
        tps="TP13",
        needs="Section 4 (the MCU is fitted; it does not need to run).",
        steps=[
            ("R1 R15 R53 R65", "Small parts."),
            ("C5", "Ceramic, no polarity."),
            ("Q1", "AO3400A, SOT-23: check the pinout on the footprints "
                   "sheet."),
            ("J3", "4-pin screw terminal, last."),
        ],
        test=[
            "12 V on J2, limit 0.3 A. Nothing wired to J3. TP13 (ESTOP_SENSE) "
            "reads <b>3.3 V</b>, pulled up by R1.",
            "Bench link A1 to A2 on J3 (pole A closed). TP13 falls to about "
            "<b>0.30 V</b> (R65 and R1 divide it).",
            "Remove the link. TP13 returns to 3.3 V.",
            "Press and hold SW1 (MCU in reset). Probe the free pad of R15 (not "
            "the 3V3 pad): it reads <b>3.3 V</b>, drivers disabled.",
            "Pole B (ENN) is tested with firmware that drives DRV_EN high "
            "(design step 6): DRV_ENN falls only while B1 to B2 is linked. Pole "
            "A has no effect on it. Leave this item open until then.",
            "Power off.",
        ],
        note=["An unused e-stop: both poles stay linked permanently. Without "
              "pole B linked, the drivers never enable."],
        stop=["TP13 does not fall when A is closed, or stays low with A open "
              "(a short).",
              "DRV_ENN low while SW1 holds reset (Q1 leaking, or R53 missing)."],
    ),
    dict(
        title="Endstop inputs and sensor supply",
        tps="",
        needs="Section 4 (3V3 working).",
        steps=[
            ("F3", "PPTC 0.1 A, 1206, no polarity. <b>First:</b> C63 is 0.6 mm "
                   "from its pads."),
            ("R40-R52", "Small parts, 0603."),
            ("C55 C56", "10 nF 100 V, for E0 and E1."),
            ("C57-C61", "100 nF 50 V."),
            ("C63", "10 µF, sensor supply."),
            ("J11-J17", "Seven 3-pin pieces snapped from the 40-pin strip, "
                        "last. Solder them with the board flat."),
        ],
        test=[
            "12 V on J2 (or USB). C63 pad (3V3_SNS) reads <b>3.3 V</b>.",
            "On each endstop connector J11-J16, pin 1 is 3V3 and pin 2 is GND. "
            "Pin 3 (SIG) reads about <b>3.3 V</b> with nothing connected.",
            "Short SIG to GND (pin 2) with a jumper, one connector at a time: "
            "SIG reads <b>0 V</b>.",
            "J17 (analogue): pin 1 reads 3.3 V and pin 2 reads 0 V. Pin 3 (AIN) "
            "has no pull-up, so it has no idle level to check. Leave it for the "
            "sensor.",
            "Set the wired endstops in the check example: in examples/check.rs, "
            "replace Config::default() with Config { endstops: [...], "
            "..Config::default() } and give each wired E0-E5 its kind (Switch "
            "or Hall). Reflash check. A shorted endstop shows as a warning "
            "('triggered at rest'); the others show idle.",
            "Power off.",
        ],
        stop=["Pin 1 not at 3.3 V (a short on the rail: check F3 and the "
              "connector).",
              "An idle SIG reads low.",
              "Any SIG pin at 5 V or 24 V: stop. Sensors are 3.3 V only."],
    ),
    dict(
        title="Shared UART bus and axis M0 (first driver)",
        tps="TP9 TP10 TP14",
        needs="Sections 5 and 6 (enable chain and endstops tested).",
        steps=[
            ("R20 R21", "0.11 Ω, 2512 sense resistors. <b>First:</b> wide "
                        "pads, 0.5 mm from U5 and C32."),
            ("R13 R14 R22 R23 R24 R25 R62", "Small parts. R13 and R14 are "
                                            "the shared UART bus, fitted "
                                            "here once: M1 and M2 use them. "
                                            "R13, R14 and R62 are 1 mm from "
                                            "the ESP32 module: fine tip."),
            ("C33-C38", "Ceramics, no polarity. C34 is the 5 V pad."),
            ("C32", "1210, 50 V, no polarity."),
            ("C31", "220 µF can: + toward VMOTOR."),
            ("J8", "Motor header, last. Mark pin 1."),
        ],
        test=[
            "Power off. VMOTOR to GND still high resistance. Each sense resistor "
            "(R20, R21) reads about <b>0.11 Ω</b> across its pads.",
            "12 V on J2, limit 0.3 A, no motor. The driver's 5 V pad (C34, "
            "M0_5VOUT) reads about <b>5 V</b>.",
            "Run check. The M0 line reads 'ok: step, dir, diag, enable, straps, "
            "charge pump, temperature'. M1 and M2 read 'silent' at this stage.",
            "The design also reads IFCNT over UART (step 7). No example does "
            "that yet, so the M0 line of check stands in for it.",
            "Power off. Connect the motor to J8 (A+ A- B+ B-, pin 1 marked). "
            "Power on, 12 V, limit 0.3 A.",
            "Run the jog example with a run current of 0.3 A: set run_current_ma "
            "to 300.0 in jog.rs (the example uses 700), hold_current_ma to half "
            "that. M0 moves back and forth 20 mm, smoothly.",
            "Power off. If the motor buzzes without moving, swap one coil pair "
            "(A+/A- or B+/B-) and retest.",
        ],
        commands=[
            "cargo run --release --example check",
            "cargo run --release --example jog",
        ],
        stop=["check reports a FAIL on M0.",
              "Driver or motor hot to touch within a minute.",
              "The motor buzzes without moving after one coil swap."],
    ),
    dict(
        title="Axis M1 (second driver)",
        tps="",
        needs="Section 7: M0 passes check and moves a motor.",
        steps=[
            ("R26 R27", "0.11 Ω, 2512 sense resistors, first."),
            ("R28 R29 R30 R31 R63", "Small parts. R63 is 1 mm from the ESP32 "
                                   "module: fine tip."),
            ("C41-C46", "Ceramics, no polarity."),
            ("C40", "1210, 50 V, no polarity."),
            ("C39", "220 µF can: + toward VMOTOR."),
            ("J9", "Motor header, last. Mark pin 1."),
        ],
        test=[
            "Power off. VMOTOR to GND still high resistance. R26 and R27 read "
            "about <b>0.11 Ω</b>.",
            "12 V, limit 0.3 A, no motor. The driver's 5 V pad (C42, M1_5VOUT) "
            "reads about <b>5 V</b>.",
            "Run check. M0 and M1 read ok. M2 reads 'silent'.",
            "Power off. Connect the motor to J9. Power on, 12 V, limit 0.3 A.",
            "In jog.rs change the axis index from 0 to 1. Run the jog example. "
            "M1 moves smoothly.",
            "Power off.",
        ],
        commands=["cargo run --release --example check",
                  "cargo run --release --example jog"],
        stop=["check reports a FAIL on M1.",
              "Driver or motor hot to touch within a minute.",
              "The motor buzzes without moving after one coil swap."],
    ),
    dict(
        title="Axis M2 (third driver)",
        tps="",
        needs="Section 8: M1 passes check and moves a motor.",
        steps=[
            ("R32 R33", "0.11 Ω, 2512 sense resistors, first."),
            ("R34 R35 R36 R37 R64", "Small parts. R64 is 1 mm from the ESP32 "
                                   "module: fine tip."),
            ("C49-C54", "Ceramics, no polarity."),
            ("C48", "1210, 50 V, no polarity."),
            ("C47", "220 µF can: + toward VMOTOR."),
            ("J10", "Motor header, last. Mark pin 1."),
        ],
        test=[
            "Power off. VMOTOR to GND still high resistance. R32 and R33 read "
            "about <b>0.11 Ω</b>.",
            "12 V, limit 0.3 A, no motor. The driver's 5 V pad (C50, M2_5VOUT) "
            "reads about <b>5 V</b>.",
            "Run check. M0, M1 and M2 all read ok.",
            "Power off. Connect the motor to J10. Power on, 12 V, limit 0.3 A.",
            "In jog.rs change the axis index to 2. Run the jog example. M2 "
            "moves smoothly.",
            "Power off.",
        ],
        commands=["cargo run --release --example check",
                  "cargo run --release --example jog"],
        stop=["check reports a FAIL on M2.",
              "Driver or motor hot to touch within a minute.",
              "The motor buzzes without moving after one coil swap."],
    ),
    dict(
        title="Outputs, RGB strip and aux power",
        tps="",
        needs="Section 3 (rails). Sections 7-9 first: drivers proven before "
              "outputs (sheet 9, step 8).",
        steps=[
            ("R54 R55 R56 R57 R58", "Small parts. R58 is 1 mm from the ESP32 "
                                   "module: fine tip."),
            ("Q2 Q3", "AO3400A, SOT-23. Fit them before D2 and D3, which "
                      "are 0.4 mm away."),
            ("C62", "1210, RGB reservoir, no polarity."),
            ("D2 D3", "SS36. Band (cathode) to the rail: D2 toward 5V_SYS, "
                      "D3 toward VMOTOR."),
            ("D6", "SS36. Anode on 5V_SYS, band toward the RGB strip (J20)."),
            ("J18 J19 J20 J21", "Screw terminals, last."),
        ],
        test=[
            "12 V on J2, no load on any output. J21 reads VMOTOR, 5V_SYS, 3V3 "
            "and GND on its four pins.",
            "OUT1 off: put a <b>100 Ω</b> resistor across J18 (5 V output). The "
            "load reads <b>0 V</b>.",
            "OUT2 off: put a <b>470 Ω</b> resistor across J19. The load reads "
            "<b>0 V</b>.",
            "OUT1 and OUT2 on: <b>not testable yet</b>. No firmware drives them "
            "(DESIGN_NOTES: wired and waiting). Leave this item open.",
            "RGB strip: <b>not testable yet</b>. Leave the strip unplugged until "
            "firmware drives it.",
            "Power off.",
        ],
        stop=["The load is not 0 V with an output idle (Q2 or Q3 leaking or "
              "shorted).",
              "Any screw terminal hot to touch."],
    ),
    dict(
        title="Whole board",
        tps="",
        needs="Sections 0 to 10.",
        steps=[],
        test=[
            "Run check with everything fitted, from the barrel supply. No FAIL "
            "line. A warning is allowed only for an endstop parked on a datum.",
            "Cold-start from the real supply <b>12 times</b> (sheet 9, step 9). "
            "F1 must not open. If it nuisance-trips, use the 6.3 A Slo-Blo "
            "045406.3MR in the same holder.",
            "Run the jog example on M0, M1 and M2 in turn at 0.3 A. Each axis "
            "moves.",
        ],
        stop=["A section whose test fails. Go back to it before moving on."],
    ),
]

for _sec in SECTIONS:
    _refs = [r for refs, _ in _sec["steps"] for r in E(refs)]
    _sec["refs"] = " ".join(_refs + _sec["tps"].split())
if sorted(SECTIONS[0]["refs"].split()) != sorted(HOT_PLATE.split()):
    raise SystemExit("section 0 must hold exactly the hot plate parts: " + HOT_PLATE)


def part_rows(refs, parts):
    """BOM-style rows for the given references, in the order given, one row per BOM line."""
    groups = {}
    for ref in refs:
        key = b.VALUE_MAP[b.split(ref)[0]][parts[ref]]
        groups.setdefault(key, []).append(ref)
    rows = []
    for key, members in groups.items():
        p = b.LIB[key]
        rows.append((len(members), " ".join(members), p["value"], p["pkg"],
                     p["mpn"]))
    return rows


def check_assignment(parts, nets):
    """Every placed part in exactly one section, and no unknown reference."""
    owner = {}
    for n, sec in enumerate(SECTIONS):
        for ref in sec["refs"].split():
            if ref not in parts:
                raise SystemExit("section %d lists unknown part %s" % (n, ref))
            if ref in owner:
                raise SystemExit("%s is in sections %d and %d"
                                 % (ref, owner[ref], n))
            owner[ref] = n
    missing = sorted(set(parts) - set(owner), key=b.split)
    if missing:
        raise SystemExit("parts in no section: %s" % " ".join(missing))
    return owner


def probe_rows(parts, nets, owner):
    """Test point, the net it probes, and the section that uses it."""
    rows = []
    for ref in sorted((r for r in parts if b.split(r)[0] == "TP"),
                      key=b.split):
        net = next(n for n, members in nets.items()
                   if any(r == ref for r, _ in members))
        rows.append((ref, net.replace(" = ", " / "), owner[ref]))
    return rows


PCB = os.path.join(HW, "kicad", "omnimotion.kicad_pcb")
MECH = re.compile(r"MH\d+")  # mounting holes: in no section, always drawn as fitted
HOLE = "#fff"
BODY_KINDS = ("fp_line", "fp_rect", "fp_circle", "fp_poly")


def fmt(v):
    s = "%.3f" % v
    return s.rstrip("0").rstrip(".") if "." in s else s


def pts(points):
    return " ".join(fmt(x) + "," + fmt(y) for x, y in points)


def rot(x, y, deg):
    a = math.radians(deg)
    return x * math.cos(a) + y * math.sin(a), -x * math.sin(a) + y * math.cos(a)


def place(x, y, r, lx, ly):
    """Footprint-local point to board coordinates (KiCad turns counter-clockwise)."""
    dx, dy = rot(lx, ly, r)
    return x + dx, y + dy


def at3(node):
    v = k.nums(node, "at") or [0.0, 0.0]
    return v[0], v[1], (v[2] if len(v) > 2 else 0.0)


def xy(node, name):
    v = k.nums(node, name)
    return v[0], v[1]


def layer(node):
    return k.child(node, "layer")[1]


def stroke_width(node):
    st = k.child(node, "stroke")
    w = k.nums(st, "width") if st else k.nums(node, "width")
    return 1.1  # px on the page, whatever the zoom (non-scaling-stroke)


def body_svg(fp_at, node):
    """A footprint's outline (F.Fab, no silkscreen), in black, in board coordinates."""
    x, y, r = fp_at
    sw = fmt(stroke_width(node))

    def P(px, py):
        return place(x, y, r, px, py)

    if node[0] == "fp_line":
        a, b_ = P(*xy(node, "start")), P(*xy(node, "end"))
        return '<path d="M%s %sL%s %s" fill="none" stroke="#000" stroke-width="%s" vector-effect="non-scaling-stroke"/>' % (
            fmt(a[0]), fmt(a[1]), fmt(b_[0]), fmt(b_[1]), sw)
    if node[0] == "fp_rect":
        (x1, y1), (x2, y2) = xy(node, "start"), xy(node, "end")
        corners = [(x1, y1), (x2, y1), (x2, y2), (x1, y2)]
        return '<polygon points="%s" fill="none" stroke="#000" stroke-width="%s" vector-effect="non-scaling-stroke"/>' % (
            pts([P(*c) for c in corners]), sw)
    if node[0] == "fp_circle":
        cx, cy = P(*xy(node, "center"))
        c, e = xy(node, "center"), xy(node, "end")
        rad = math.hypot(e[0] - c[0], e[1] - c[1])
        return '<circle cx="%s" cy="%s" r="%s" fill="none" stroke="#000" stroke-width="%s" vector-effect="non-scaling-stroke"/>' % (
            fmt(cx), fmt(cy), fmt(rad), sw)
    pl = k.child(node, "pts")
    return '<polygon points="%s" fill="none" stroke="#000" stroke-width="%s" vector-effect="non-scaling-stroke"/>' % (
        pts([P(float(p[1]), float(p[2])) for p in k.children(pl, "xy")]), sw)


def pad_svg(fp_at, pad):
    """Copper takes the class colour of its <use>; drill holes are always dark."""
    x, y, r = fp_at
    px, py, pr = at3(pad)

    def P(lx, ly):
        return place(x, y, r, lx, ly)

    out = []
    size = k.nums(pad, "size")
    if pad[2] != "np_thru_hole" and size:
        w, h = size
        cx, cy = P(px, py)
        if pad[3] == "circle":
            out.append('<circle cx="%s" cy="%s" r="%s"/>' % (fmt(cx), fmt(cy), fmt(w / 2)))
        else:
            corners = []
            for sx, sy in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                dx, dy = rot(sx * w / 2, sy * h / 2, pr)
                corners.append(P(px + dx, py + dy))
            out.append('<polygon points="%s"/>' % pts(corners))
    drill = k.nums(pad, "drill")
    if drill:
        cx, cy = P(px, py)
        out.append('<circle cx="%s" cy="%s" r="%s" fill="%s"/>'
                   % (fmt(cx), fmt(cy), fmt(min(drill) / 2), HOLE))
    return "".join(out)


def extent(fp_at, fp, pads):
    """Bounding box (x0, y0, x1, y1) of a footprint's F.Fab outline and pads, in board mm."""
    x, y, r = fp_at
    out = []
    for n in fp:
        if not (isinstance(n, list) and n and n[0] in BODY_KINDS and layer(n) == "F.Fab"):
            continue
        if n[0] == "fp_circle":
            c, e = xy(n, "center"), xy(n, "end")
            rad = math.hypot(e[0] - c[0], e[1] - c[1])
            local = [(c[0] - rad, c[1] - rad), (c[0] + rad, c[1] + rad)]
        elif n[0] == "fp_poly":
            local = [(float(q[1]), float(q[2])) for q in k.children(k.child(n, "pts"), "xy")]
        elif n[0] == "fp_rect":
            (x1, y1), (x2, y2) = xy(n, "start"), xy(n, "end")
            local = [(x1, y1), (x2, y1), (x2, y2), (x1, y2)]
        else:
            local = [xy(n, "start"), xy(n, "end")]
        out += [place(x, y, r, *q) for q in local]
    for pad in pads:
        px, py, pr = at3(pad)
        w, h = k.nums(pad, "size") or (0.0, 0.0)
        for sx, sy in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
            dx, dy = rot(sx * w / 2, sy * h / 2, pr)
            out.append(place(x, y, r, px + dx, py + dy))
    return (min(a for a, _ in out), min(b_ for _, b_ in out),
            max(a for a, _ in out), max(b_ for _, b_ in out))


def pcb_board():
    """Everything the figures draw, once: each footprint's outline and pads, and the board edge.

    No tracks, no vias, no copper, no board fill. Bare test pads (TP) are drawn as
    open rings: they are probed, not soldered."""
    t = k.sexpr(open(PCB, encoding="utf-8").read())
    defs, refs, boxes = [], [], {}
    for fp in k.children(t, "footprint"):
        ref = k.props(fp)["Reference"]
        if MECH.fullmatch(ref):
            continue
        fp_at = at3(fp)
        pads = k.children(fp, "pad")
        body = [body_svg(fp_at, n) for n in fp
                if isinstance(n, list) and n and n[0] in BODY_KINDS and layer(n) == "F.Fab"]
        refs.append(ref)
        boxes[ref] = extent(fp_at, fp, pads)
        if b.split(ref)[0] == "TP":
            defs.append('<g id="fp-%s" fill="#fff" stroke="#000" stroke-width="1.1" vector-effect="non-scaling-stroke">%s</g>'
                        % (ref, "".join(pad_svg(fp_at, p) for p in pads)))
        else:
            defs.append('<g id="fp-%s">%s%s</g>' % (
                ref, "".join(body), "".join(pad_svg(fp_at, p) for p in pads)))

    edge = []
    for n in t:
        if isinstance(n, list) and n and n[0] in ("gr_line", "gr_arc") and layer(n) == "Edge.Cuts":
            edge += [xy(n, "start"), xy(n, "end")]
    x0, x1 = min(a for a, _ in edge), max(a for a, _ in edge)
    y0, y1 = min(b_ for _, b_ in edge), max(b_ for _, b_ in edge)
    defs.append('<rect id="board" x="%s" y="%s" width="%s" height="%s" rx="1" fill="none" '
                'stroke="#000" stroke-width="1" vector-effect="non-scaling-stroke" '
                'stroke-dasharray="4 3"/>'
                % (fmt(x0), fmt(y0), fmt(x1 - x0), fmt(y1 - y0)))
    return {"defs": "".join(defs), "refs": refs, "boxes": boxes,
            "edge": (x0, y0, x1 - x0, y1 - y0)}


MAX_W, MAX_H, MAX_ZOOM = 118.0, 92.0, 4.0  # mm on the page, and page mm per board mm
FULL_H = 76.0  # full-board figures (sections 0 and the last)


def figure(n, owner, board):
    """Section n's parts only: black outlines and pads on white, cropped and zoomed to them."""
    last = len(SECTIONS) - 1
    mine = [r for r in board["refs"]
            if (r in owner if n == last else owner.get(r) == n)]
    if not mine:
        return "", ""
    ex, ey, ew, eh = board["edge"]
    if n == last or n == 0:
        crop = (ex - 3, ey - 3, ew + 6, eh + 6)
    else:
        x0 = min(board["boxes"][r][0] for r in mine) - 5
        y0 = min(board["boxes"][r][1] for r in mine) - 6
        x1 = max(board["boxes"][r][2] for r in mine) + 5
        y1 = max(board["boxes"][r][3] for r in mine) + 5
        w, h = max(x1 - x0, 40.0), max(y1 - y0, 28.0)
        crop = (x0 - (w - (x1 - x0)) / 2, y0 - (h - (y1 - y0)) / 2, w, h)
    cx, cy, cw, ch = crop
    zoom = min(MAX_W / cw, (FULL_H if n in (0, last) else MAX_H) / ch, MAX_ZOOM)
    fs = 2.3 / zoom  # label height of 2.3 mm on the page
    uses, labels = [], []
    for ref in mine:
        x0_, y0_, x1_, y1_ = board["boxes"][ref]
        uses.append('<use href="#fp-%s" class="cur"/>' % ref)
        if y1_ - y0_ < 7.0 and x1_ - x0_ < 12.0:   # small part: label above it
            lx, ly = (x0_ + x1_) / 2, y0_ - fs * 0.75
        else:
            lx, ly = (x0_ + x1_) / 2, (y0_ + y1_) / 2
        labels.append('<text class="lbl" style="font-size:%spx;stroke-width:%spx" x="%s" y="%s">%s</text>'
                      % (fmt(fs), fmt(fs * 0.28), fmt(lx), fmt(ly), ref))
    main = ('<svg class="pcb" viewBox="%s %s %s %s" width="%smm" height="%smm" role="img" '
            'aria-label="Board for section %d"><use href="#board"/>%s%s</svg>'
            % (fmt(cx), fmt(cy), fmt(cw), fmt(ch), fmt(cw * zoom), fmt(ch * zoom), n,
               "".join(uses), "".join(labels)))
    count = sum(1 for r in mine if b.split(r)[0] != "TP")
    if n == last:
        text = "Every part on the board (%d). Dashed line: board edge." % count
    else:
        text = ("The %d part%s to solder in this section. Dashed line: board edge."
                % (count, "" if count == 1 else "s"))
        if any(b.split(r)[0] == "TP" for r in mine):
            text += " Open rings: bare test pads, nothing to solder."
    inset = ""
    if cw * ch < 0.6 * (ew + 6) * (eh + 6):
        inset = ('<svg class="inset" viewBox="%s %s %s %s" width="22mm" height="22mm" '
                 'role="img" aria-label="Where on the board"><use href="#board"/>'
                 '<rect x="%s" y="%s" width="%s" height="%s" fill="none" stroke="#000" '
                 'stroke-width="2" vector-effect="non-scaling-stroke"/></svg>'
                 % (fmt(ex - 2), fmt(ey - 2), fmt(ew + 4), fmt(eh + 4),
                    fmt(cx), fmt(cy), fmt(cw), fmt(ch)))
        text += " Box in the small board: the area shown."
    return main, '<div class="cap">%s<span>%s</span></div>' % (inset, text)


def render_steps(sec, parts):
    """The solder table, one numbered step per row group, in solder order."""
    out = ['<table class="parts"><tr><th>Step</th><th>Reference</th><th>Part</th>'
           "<th>Manufacturer P/N</th><th>How</th></tr>"]
    for number, (spec, how) in enumerate(sec["steps"], 1):
        rows = part_rows(E(spec), parts)
        for n, (qty, refs, value, pkg, mpn) in enumerate(rows):
            span = ' rowspan="%d"' % len(rows)
            out.append("<tr>%s<td>%s%s</td><td>%s, %s</td><td class=\"mpn\">%s</td>%s</tr>" % (
                '<td class="step"%s>%d</td>' % (span, number) if n == 0 else "",
                "<b>%d&times;</b> " % qty if qty > 1 else "", refs,
                html.escape(value), html.escape(pkg), html.escape(mpn),
                '<td class="how"%s>%s</td>' % (span, how) if n == 0 else ""))
    out.append("</table>")
    return out


def render_section(n, sec, parts, fig):
    svg, side = fig
    stop = ""
    if sec["stop"]:
        stop = ('<h3>Stop if</h3><ul class="stop">%s</ul>'
                % "".join("<li>%s</li>" % t for t in sec["stop"]))
    needs = '<p class="needs"><b>Needs:</b> %s</p>' % sec["needs"]
    out = ['<article class="sec">',
           '<h2><span class="num">%d</span> %s</h2>' % (n, sec["title"])]
    if svg:
        out.append('<div class="top"><div class="figcol">%s</div>'
                   '<div class="side">%s%s%s%s</div></div>'
                   % (svg, side, "".join('<div class="box">%s</div>' % t
                                         for t in sec.get("side", [])), needs, stop))
    else:
        out.append(needs + stop)
    for text in sec.get("intro", []):
        out.append('<div class="box">%s</div>' % text)
    if sec["steps"]:
        out += render_steps(sec, parts)
    for text in sec.get("note", []):
        out.append('<div class="box">%s</div>' % text)
    if sec["test"]:
        out.append("<h3>Test</h3><ol class=\"tests\">")
        out += ['<li><span class="tick">&#9744;</span><span>%s</span></li>' % t
                for t in sec["test"]]
        out.append("</ol>")
    if sec.get("commands"):
        out.append("<pre>%s</pre>" % html.escape("\n".join(sec["commands"])))
    out.append("</article>")
    return "\n".join(out)


CSS = """
@page { size: A4; margin: 11mm 12mm 11mm; }
* { box-sizing: border-box; }
body { font: 8.8pt/1.3 -apple-system, "Helvetica Neue", Arial, sans-serif;
       color: #111; margin: 0; }
h1 { font-size: 19pt; margin: 0 0 1mm; }
.subtitle { color: #444; margin: 0 0 4mm; }
h2 { font-size: 13pt; margin: 0 0 1.5mm; padding-bottom: 1mm;
     border-bottom: 2px solid #111; }
h2 .num { display: inline-block; min-width: 8mm; color: #fff; background: #111;
          text-align: center; border-radius: 1mm; margin-right: 2mm;
          font-size: 12pt; padding: 0.4mm 1mm; }
h3 { font-size: 8pt; margin: 2mm 0 0.7mm; text-transform: uppercase;
     letter-spacing: .05em; color: #333; }
article.sec { break-before: page; }
.needs { margin: 0 0 1.5mm; color: #222; }
table { border-collapse: collapse; width: 100%; }
th, td { border: 1px solid #999; padding: 0.6mm 1.3mm; text-align: left;
         vertical-align: top; font-size: 8pt; }
th { background: #e9e9e9; font-weight: 600; }
td.qty { width: 9mm; text-align: center; }
tr { break-inside: avoid; }
ul, ol { margin: 0; padding-left: 5mm; }
ul.plain li, ol.plain li { margin: 0.6mm 0; }
ol.tests { list-style: none; padding-left: 0; }
ol.tests li { display: flex; gap: 1.5mm; margin: 0.7mm 0; break-inside: avoid; }
.box { border: 1.2px solid #111; padding: 1mm 2mm; margin: 1.3mm 0; font-size: 8.4pt;
       break-inside: avoid; }
.tick { font-size: 10pt; line-height: 1.2; min-width: 4mm; }
ol.tests li > span:last-child { flex: 1; }
ul.stop { list-style: none; padding-left: 0; }
ul.stop li::before { content: "\\2715\\00a0\\00a0"; font-weight: 700; }
ul.stop li { margin: 0.6mm 0; }
pre { background: #f3f3f3; border: 1px solid #bbb; padding: 1.5mm 2.5mm;
      font: 7.6pt/1.25 Menlo, Consolas, monospace; white-space: pre-wrap;
      margin: 1mm 0; break-inside: avoid; padding: 1mm 2mm; }
code { font: 8.6pt Menlo, Consolas, monospace; }
.line { display: inline-block; border-bottom: 1px solid #333; width: 26mm;
        vertical-align: bottom; }
.line.short { width: 14mm; } .line.wide { width: 52mm; }
table.overview td:first-child { width: 10mm; text-align: center; }
.cover-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 4mm; }
.top { display: grid; grid-template-columns: 118mm 1fr; gap: 3mm; margin-bottom: 1mm; }
.figcol svg.pcb { display: block; }
.cap svg.inset { flex: none; border: 0.6px solid #999; }
.side { font-size: 8.2pt; }
.cap { display: flex; gap: 2mm; align-items: flex-start; color: #333; font-size: 7.6pt;
       margin-bottom: 1.2mm; }
.side .needs { margin: 0 0 1mm; }
.side ul.stop li { margin: 0.3mm 0; }
td.mpn { font-size: 7.2pt; }
.cur { fill: #000; stroke: none; }
.lbl { font-family: Helvetica, Arial, sans-serif; font-weight: 700; fill: #000;
       stroke: #fff; paint-order: stroke; text-anchor: middle;
       dominant-baseline: central; }
td.step { width: 7mm; text-align: center; font-weight: 700; }
td.how { width: 62mm; }
"""


def build():
    doc = g.build()
    parts = {}
    for s in doc.sheets:
        for ref, val in s.parts:
            parts[ref] = val
    nets = doc.netlist()
    owner = check_assignment(parts, nets)

    cover = [
        "<h1>Omnimotion Rev B: assembly and bring-up guide</h1>",
        '<p class="subtitle">Solder one section, test it, sign it off, then '
        "go on. Generated %s from the schematic.</p>" % date.today().isoformat(),
        '<div class="cover-grid"><div>',
        "<h3>Rules</h3><ul class=\"plain\">",
    ]
    cover += ["<li>%s</li>" % r for r in POWER_RULES]
    cover += ["</ul></div><div>", "<h3>Tools</h3><ul class=\"plain\">"]
    cover += ["<li>%s</li>" % t for t in TOOLS]
    cover += ["</ul></div></div>"]

    cover.append("<h3>Sections, in order</h3>")
    cover.append('<table class="overview"><tr><th>No.</th><th>Section</th>'
                 "<th>Parts</th><th>Needs</th></tr>")
    for n, sec in enumerate(SECTIONS):
        count = len(sec["refs"].split())
        cover.append("<tr><td>%d</td><td>%s</td><td>%s</td><td>%s</td></tr>"
                     % (n, sec["title"],
                        "%d placed" % count if count else "none",
                        sec["needs"]))
    cover.append("</table>")

    board = pcb_board()
    unplaced = [r for r in owner if r not in board["refs"]]
    stray = [r for r in board["refs"] if r not in owner and not MECH.fullmatch(r)]
    if unplaced or stray:
        raise SystemExit("PCB disagrees with the sections: not on the PCB %s, not in a "
                         "section %s" % (unplaced, stray))
    defs = ('<svg width="0" height="0" style="position:absolute" aria-hidden="true">'
            "<defs>%s</defs></svg>" % board["defs"])

    body = [render_section(n, sec, parts, figure(n, owner, board))
            for n, sec in enumerate(SECTIONS)]

    probes = probe_rows(parts, nets, owner)
    tail = ['<article class="sec">',
            '<h2><span class="num">P</span> Probe points</h2>',
            '<table class="parts"><tr><th>Point</th><th>Net</th>'
            "<th>Section</th></tr>"]
    tail += ["<tr><td>%s</td><td>%s</td><td>%d</td></tr>"
             % (ref, html.escape(net), sec) for ref, net, sec in probes]
    tail += ["</table>",
             '<p class="needs">TP5 and TP6 are both GND. Use TP5 as the '
             "common ground for the scope and the multimeter.</p>",
             "</article>"]

    return ("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">"
            "<title>Omnimotion Rev B assembly guide</title>"
            "<style>%s</style></head><body>\n%s\n%s\n%s\n%s\n</body></html>\n"
            % (CSS, defs, "\n".join(cover), "\n".join(body), "\n".join(tail)))


def main():
    text = build()
    with open(OUT_HTML, "w", encoding="utf-8") as f:
        f.write(text)
    print("wrote", os.path.relpath(OUT_HTML, HW))
    chrome = CHROME if os.path.exists(CHROME) else shutil.which("chromium")
    if not chrome:
        print("no Chrome found: print the HTML from a browser instead")
        return
    subprocess.run([chrome, "--headless=new", "--disable-gpu",
                    "--no-pdf-header-footer", f"--print-to-pdf={OUT_PDF}",
                    "file://" + OUT_HTML], check=True,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    print("wrote", os.path.relpath(OUT_PDF, HW))


if __name__ == "__main__":
    main()
