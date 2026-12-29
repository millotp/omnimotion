"""Omnimotion: what its schematic values are, and why each part is there."""

TITLE = "Omnimotion Rev B"

# designator prefix -> raw schematic value -> key in scripts/parts.py, in BOM line order
VALUES = {
    "U": {
        "LMR33630ADDA": "U_LMR33630",
        "TPS2116DRL": "U_TPS2116",
        "AMS1117-3.3": "U_AMS1117",
        "ESP32-S3-WROOM-1-N16R8": "U_ESP32",
        "TMC2209-LA-T": "U_TMC2209",
    },
    "Q": {"AO3400A": "Q_AO3400A"},
    "D": {
        "SMCJ26A": "D_TVS",
        "SS36": "D_SS36",
        "USBLC6-2SC6": "D_USBLC6",
        "WS2812B-V5": "D_WS2812",
        "red 0805": "D_LEDR",
        "grn  VMOTOR": "D_LEDG",
        "grn  5 V": "D_LEDG",
        "grn  3V3": "D_LEDG",
    },
    "L": {"8.2 \u00b5H  \u2265 6 A": "L_BUCK"},
    "F": {"6.3 A / 125 V": "F_MAIN", "0.5 A PTC": "F_USB", "0.1 A PTC": "F_SENSOR"},
    "R": {
        "0.11 \u03a9 1%": "R_0R11",
        "470 R": "R_470R",
        "1 k": "R_1K",
        "4.7 k": "R_4K7",
        "5.1 k 1%": "R_5K1",
        "10 k": "R_10K",
        "22 k": "R_22K",
        "24.9 k": "R_24K9",
        "33 k": "R_33K",
        "47 k": "R_47K",
        "100 k": "R_100K",
        "470 k": "R_470K",
        "680 k": "R_680K",
    },
    "C": {
        "22 nF 50 V": "C_22N",
        "10 nF 16 V": "C_10N",
        "220 nF 50 V": "C_220N",
        "100 nF 50 V": "C_100N",
        "1 \u00b5F 16 V": "C_1U16",
        "4.7 \u00b5F 50 V": "C_4U7",
        "10 \u00b5F 16 V": "C_10U16",
        "10 \u00b5F 50 V": "C_10U50",
        "22 \u00b5F 16 V": "C_22U",
        "22 \u00b5F tant 16 V": "C_22UT",
        "220 \u00b5F 50 V": "C_220U50",
    },
    "J": {
        "KLDX-0202-AC": "J_BARREL",
        "2P 2.54 mm screw": "J_SCREW2",
        "4P 2.54 mm screw": "J_SCREW4",
        "2P 2.54": "J_SCREW2",
        "3P 2.54 RGB": "J_SCREW3",
        "4P 2.54  AUX POWER": "J_SCREW4",
        "USB4105-GF-A": "J_USBC",
        "4P 2.54 mm": "J_HDR4",
        "4P 2.54  OLED": "J_HDR4",
        "4P 2.54  I\u00b2C EXP": "J_HDR4",
        "3P 2.54": "J_HDR3",
        "4P 2.54 MOTOR": "J_HDR4",
    },
    "SW": {"RESET": "SW_TACT", "BOOT": "SW_TACT"},
    "JP": {"0 R fitted": "JMP"},
    "TP": {"Test point": "TP_PAD"},
}

NOTES = {
    "R_0R11": (
        "TMC2209 BRA/BRB sense. 1 %, 1 W, 2512; board "
        "continuous limit is 1.4 A_RMS/axis. JLCPCB extended "
        "part, the 0.11 \u03a9 value the firmware uses."
    ),
    "R_470R": (
        "WS2812 series resistors: R53 into the on-board status "
        "pixel D5, R25 from D5 out to J20. JLCPCB basic."
    ),
    "R_1K": (
        "Endstop and analogue RC series, TMC "
        "UART TX series and output-FET "
        "gate series. JLCPCB basic."
    ),
    "R_4K7": (
        "I\u00b2C bus pull-ups (R60/R61) and PGOOD LED ballast (R41). JLCPCB basic."
    ),
    "R_5K1": (
        "USB-C CC1/CC2 pull-downs. One resistor per CC pin, never shared. JLCPCB basic."
    ),
    "R_10K": (
        "EN, BOOT, ENN, UART-idle, PGOOD and mux-ST "
        "pull-ups; endstop pull-ups; TMC2209 VREF lower leg and "
        "MS1/MS2 address straps; VMOTOR monitor lower leg; "
        "Q1 gate-source and the two "
        "output-FET gate pull-downs. JLCPCB basic."
    ),
    "R_22K": ("3V3 rail LED ballast (R44), about 60 \u00b5A. JLCPCB basic."),
    "R_24K9": (
        "LMR33630 FB lower. Datasheet 5.0 V table: "
        "V_OUT = 1.0 \u00d7 (1 + 100 k / 24.9 k). No basic-library "
        "24.9 k\u03a9, so this is an extended part."
    ),
    "R_33K": ("TMC2209 VREF top leg and the TPS2116 PR1 lower leg. JLCPCB basic."),
    "R_47K": ("5 V rail LED ballast (R43), about 60 \u00b5A. JLCPCB basic."),
    "R_100K": (
        "Buck FB top, buck EN/UVLO lower leg, TPS2116 PR1 top, "
        "the VMOTOR monitor divider into GPIO1, and the three "
        "DIAG pull-downs R57-R59, which stay fitted when a "
        "driver is left off. JLCPCB basic."
    ),
    "R_470K": (
        "VMOTOR rail LED ballast (R42): about 45 \u00b5A at "
        "24 V, 20 \u00b5A at 12 V. JLCPCB basic."
    ),
    "R_680K": (
        "LMR33630 EN/UVLO top. 680 k / 100 k \u2192 ~9.6 V "
        "start, matching a 12-24 V input. Preferred extended: "
        "no feeder-loading fee."
    ),
    "C_22N": (
        "TMC2209 charge pump CPO-CPI. Datasheet-fixed value, do "
        "not substitute. JLCPCB basic."
    ),
    "C_10N": (
        "E0/E1 endstop filters (C28/C29), for fork optical "
        "sensors: with the 10 k pull-up the release edge is "
        "0.1 ms instead of 1 ms, so a ~1 ms pulse still reads. "
        "The node is 3.3 V; 16 V minimum (50 V X7R is the JLCPCB basic part)."
    ),
    "C_220N": (
        "LMR33630 high-frequency input bypass, across VIN and "
        "PGND, so it has to be 50 V. Datasheet-fixed value. The "
        "basic-library 220 nF 0603 is only 25 V."
    ),
    "C_100N": (
        "Universal decoupling, the E2-E5 endstop "
        "and analogue-input RC filters, and C_BOOT. The 50 V "
        "rating is needed only on the VMOTOR side; the other "
        "100 nF capacitors have no voltage constraint but share "
        "this part. JLCPCB basic."
    ),
    "C_1U16": (
        "LMR33630 VCC bypass. Datasheet value, directly between "
        "VCC (~5 V) and AGND. 16 V minimum (50 V X5R is the JLCPCB basic part)."
    ),
    "C_4U7": (
        "TMC2209 5VOUT bypass, at the top of the datasheet's "
        "recommended 2.2-4.7 \u00b5F range. 1210 X7R, 50 V, keeps "
        "its capacitance at 5 V, where an 0603 X5R drops below "
        "the 2.2 \u00b5F minimum."
    ),
    "C_10U16": (
        "5 V / 3V3 bulk, ESP32 EN and USB. 16 V minimum "
        "(25 V X5R, \u00b1 20 %, is the JLCPCB basic part). No 0805 capacitors on the board."
    ),
    "C_10U50": (
        "VMOTOR and TMC VS ceramic bulk. 50 V part on a "
        "24 V rail loses ~30 % to DC bias - that is budgeted."
    ),
    "C_22U": (
        "LMR33630 output (4 \u00d7 22 \u00b5F), TPS2116 output "
        "and the RGB head-of-strip reservoir."
    ),
    "C_22UT": (
        "AMS1117 output. Deliberately tantalum: the LDO loop "
        "wants some ESR and can ring on a pure MLCC."
    ),
    "C_220U50": (
        "The only electrolytic: two on VMOTOR and one per "
        "TMC2209 VS. SMD can, reflow-friendly. Ripple rating is "
        "220 mA at 120 Hz; the 10 \u00b5F MLCCs beside each driver "
        "carry the chopper ripple."
    ),
    "D_TVS": (
        "D1 is the only input protection device on the board "
        "and does two jobs. Surge clamp: 26 V standoff clears a "
        "24 V rail. Reverse-polarity crowbar: because it is "
        "unidirectional, a backwards input forward-biases it "
        "and it opens F1 - one fuse instead of one board. "
        "Note that the 42.1 V clamp voltage is ABOVE the "
        "TMC2209 32 V and LMR33630 38 V limits, so a sustained "
        "overvoltage is survived only by blowing F1, not by "
        "clamping. Feed this board 12-24 V."
    ),
    "D_SS36": (
        "D2/D3 are the OUT1 and OUT2 flybacks, and the only "
        "clamp on either channel: the discrete AO3400A "
        "switches have no internal clamp. D4 sits in series in the "
        "WS2812 5 V feed, behind which D5 and the strip run. "
        "60 V covers the 24 V rail; "
        "using the same part on 5 V means one line item."
    ),
    "D_USBLC6": ("Place within 5 mm of J4, D+/D- straight through, no stubs."),
    "D_LEDR": (
        "D7 only: lights when the buck's PGOOD pin is LOW, "
        'i.e. "5 V rail bad". It runs off 5V_BUCK, so it '
        "only lights while the buck is up but out of "
        "regulation; a dead buck leaves it dark. Firmware "
        "status is the on-board pixel D5."
    ),
    "D_LEDG": (
        "The three rail indicators only: VMOTOR, 5 V and "
        "3V3. Firmware status is the on-board pixel D5."
    ),
    "D_WS2812": (
        "D5, the board status pixel and pixel 0 of the "
        "J20 chain. V5 because its 2.7 V V_IH takes the "
        "ESP32's 3.3 V data; it then re-drives the strip at "
        "its own supply level. Fed from RGB_5V behind D4. "
        "The datasheet needs no decoupling capacitor; "
        "C27 sits on the same rail."
    ),
    "Q_AO3400A": (
        "Q1 is the TMC2209 ENN pull-down: it pulls the "
        "shared ENN low while DRV_EN is high, and R20 holds "
        "the drivers off through reset. Q2 and Q3 are the two low-side "
        "output switches (5 V on J18, 24 V on J19), each "
        "with a 1 k gate series and a 10 k gate "
        "pull-down. Note 30 V V_DS on the 24 V channel: "
        "keep D3's flyback loop short. JLCPCB basic "
        "C20917."
    ),
    "U_LMR33630": (
        "Copy the datasheet layout exactly: C_IN on the "
        "same side, tight VIN-PGND loop, small SW node, "
        "thermal pad to GND. ADDAR is the reel pack of "
        "the same die; JLCPCB C841384."
    ),
    "U_TPS2116": (
        "VIN1 = buck (priority), VIN2 = USB. Never sees "
        "the motor rail. A FET mux rather than a diode-OR "
        "because it wins twice over: no forward drop, so "
        "5V_SYS stays at a full 5.0 V, and the buck wins "
        "by construction instead of by whichever source "
        "happens to be higher."
    ),
    "U_AMS1117": (
        "0.85 W worst case from 5 V: needs a copper pour "
        "under the tab, not just the footprint. JLCPCB "
        "basic C6186."
    ),
    "U_ESP32": (
        "GPIO35/36/37 are consumed by the octal PSRAM. "
        "Antenna must overhang the board edge with "
        "\u2265 15 mm keepout on all layers."
    ),
    "U_TMC2209": (
        "Exposed pad MUST be soldered to GND with "
        "\u2265 16 thermal vias. Address set by "
        "MS1_AD0/MS2_AD1 straps."
    ),
    "L_BUCK": (
        "Sized for 3 A output with headroom at 400 kHz; "
        "shielded so it can sit near the ADC island. KiCad "
        "has no footprint for it: Omnimotion:"
        "L_Bourns_SRP1265A is sized to the fitted part as "
        "measured (12.75 mm square, 4.0 \u00d7 3.0 mm "
        "terminals): two 4.4 \u00d7 3.8 mm hand-solder "
        "lands. Check the terminals of any substitute."
    ),
    "F_MAIN": (
        "6.3 A is the IEC value: the 154 series steps "
        "5 / 6.3 / 7 A and has no 6 A part at all. Fast-"
        "acting because the pre-assembled 154T range stops at "
        "5 A, which puts inrush on the critical path: charging the "
        "1.1 mF of VMOTOR bulk from 24 V costs V\u00b2C/2R "
        "\u2248 3 A\u00b2s at 100 m\u03a9 of source-plus-ESR "
        "against a 9.17 A\u00b2s melting I\u00b2t, but only "
        "~1.4x margin if the supply and leads are very stiff. "
        "Cold-start the finished board a dozen times on the "
        "real supply before trusting it; if it ever opens on "
        "power-up, the holder takes any Nano2, so the 6.3 A "
        "Slo-Blo 045406.3MR (75 A\u00b2s) is a fuse swap "
        "rather than a board change and costs no rating. "
        "Replaceable rather than soldered, "
        "which matters on a board you will be reworking. Do "
        "not go above 6.3 A: the 2.54 mm input terminal is "
        "a 6 A part. A "
        "resettable PTC was considered and rejected: nothing "
        "exists at 24 V with a 6 A hold, and 50 m\u03a9 of "
        "post-trip resistance at 6 A is real loss."
    ),
    "F_USB": (
        "Supports the conservative 500 mA USB-only board budget. "
        "This thermal PTC is not a precision current limiter; "
        "external loads must remain off on USB power."
    ),
    "F_SENSOR": (
        "Feeds pin 1 of the six endstop connectors only, so "
        "a pinched hall-sensor cable trips F2 instead of "
        "collapsing 3V3 under the ESP32. Six DRV5033 at "
        "3.6 mA leave 4\u00d7 margin; move up a size if you "
        "fit thirstier sensors. Unused when the endstops are "
        "plain switches."
    ),
    "JMP": (
        "USB shield to GND. JLCPCB basic. Replace with "
        "1 M\u03a9 \u2225 4.7 nF (no voltage constraint) if the "
        "shield must float."
    ),
    "SW_TACT": (
        "SW1 RESET, SW2 BOOT strap. No runtime user "
        'button. Any 2-pin "3 \u00d7 6 \u00d7 2.5 mm" '
        "SMD tactile switch has this outline."
    ),
    "J_BARREL": (
        "Through-hole jack; its normally-closed switch "
        "contact (pin 3) is unused. 3.5 A is its rating - "
        "use J2 for anything above that, including a full "
        "three-motor load. The footprint is drawn for this "
        "jack."
    ),
    "J_SCREW2": (
        "J2 DC input, J18 (5 V) and J19 (24 V) outputs. "
        "6 A makes J2 the input ceiling, just under F1's "
        "6.3 A; a three-motor load at 12-24 V draws well "
        "under that. 0.5 mm\u00b2 (20 AWG) is the largest "
        "wire it takes."
    ),
    "J_SCREW3": ("J20 addressable RGB strip (+5 V / DATA / GND)."),
    "J_SCREW4": ("J21 auxiliary power take-off."),
    "J_USBC": (
        "Mid-mount tabs must be soldered; the shield is the "
        "mechanical anchor. JLCPCB C3020560."
    ),
    "J_HDR3": (
        "J11-J16 endstops (3V3 / GND / SIG) and J17 analogue "
        "in. Through-hole, so a yanked sensor cable lifts the "
        "header rather than a pad."
    ),
    "J_HDR4": (
        "J5 debug UART, J6 OLED, J7 I\u00b2C expansion "
        "(3V3 / GND / SDA / SCL) and the motor headers J8-J10 "
        "(A+ A- B+ B-). Unkeyed: mark pin 1 on a motor "
        "housing, and never plug or unplug a motor with the "
        "board powered - that kills TMC2209s."
    ),
    "TP_PAD": (
        "Test points. Bare 1 mm pads with 2 mm keepout; probe "
        "rings are optional (Keystone 5015 fits if you want a "
        "loop)."
    ),
}

# Not drawn on the schematic: (references, qty, value, description, note)
EXTRA = [
    (
        "PCB",
        1,
        "Rev B",
        "4-layer FR-4, 1.6 mm, 1 oz outer / 1 oz inner, ENIG",
        (
            "L1 signal, L2 solid GND, L3 power planes, L4 signal + GND fill. "
            "ENIG for the QFN and the module pads."
        ),
    ),
    (
        "HS1-HS3",
        3,
        "heatsink (opt)",
        "Adhesive heatsink with a 6 x 6 mm maximum base",
        (
            "Optional above ~1.2 A_RMS per axis. Centre the base on the TMC2209 "
            "with electrically insulating thermal adhesive and check clearance to "
            "the adjacent capacitors."
        ),
    ),
]

# Parts whose land here differs from the one in scripts/parts.py
FOOTPRINTS = {}

# Two-pad parts joined to the GND fills without thermal spokes, for tools/pcb.py relief
SOLID = {
    "F1",
    "D1",
    "D2",
    "D3",
    "D4",
    "C8",
    "C16",
    "C24",
    "C25",
    "C26",
    "C36",
    "C37",
    "C38",
    "C41",
    "C42",
    "C43",
    "C44",
    "C45",
    "C46",
}

# Things to look at on the printed footprint sheet, keyed by manufacturer P/N. "!" notes
# are problems, the rest are reminders.
SHEET_NOTES = {
    "KLDX-0202-AC": "Rated 3.5 A; use J2 above that.",
    "ESP32-S3-WROOM-1-N16R8": "U7 has twelve 0.30 mm thermal drills in "
    "the original 0.60 mm pads under its exposed ground land.",
    "USB4105-GF-A": "Project copy of the KiCad footprint: the four ground "
    "lands are shortened from 1.15 to 1.00 mm, centres unchanged.",
    "XT220UF50V90RV0078": "KiCad's 10 × 10.5 mm can land.",
    "1206L050/15YR": "Generic 1206 land; Littelfuse 1206L pads are similar.",
    "1206L010/60WR": "Generic 1206 land; Littelfuse 1206L pads are similar.",
}
