#!/usr/bin/env python3
"""Build omnimotion_BOM.csv straight out of the KiCad schematic.

Every placed symbol becomes part of a BOM line, so the BOM cannot drift away
from the schematic: each value maps to exactly one BOM line, and any value
that is not in VALUE_MAP below is reported as an error instead of being
silently dropped.

Run:  python3 scripts/gen_bom.py [--check]
"""

import csv
import io
import os
import re

import kicadlib

# ---------------------------------------------------------------------------
# part library: key -> BOM line data
# ---------------------------------------------------------------------------
R = "Thick film chip resistor, 1 %, 100 mW"
RES = "Uni-Royal"
CER = "MLCC, X7R"


def r(val, mpn, lcsc, pkg="0603", desc=R, note=""):
    return {
        "value": val,
        "desc": desc + ", " + pkg,
        "mfr": RES,
        "mpn": mpn,
        "pkg": pkg,
        "rating": "\u2265 50 V working",
        "note": note,
        "lcsc": lcsc,
    }


def c(val, mpn, lcsc, pkg, rating, desc=CER, mfr="Samsung", note=""):
    """A capacitor line; its value always carries the voltage rating."""
    return {
        "value": val + " " + rating,
        "desc": desc + ", " + pkg,
        "mfr": mfr,
        "mpn": mpn,
        "pkg": pkg,
        "rating": rating,
        "note": note,
        "lcsc": lcsc,
    }


LIB = {
    # ---------------------------------------------------------- resistors
    "R_0R11": {
        "value": "0.11 \u03a9 1 %",
        "mfr": "Yageo",
        "mpn": "RL2512FK-070R11L",
        "pkg": "2512",
        "lcsc": "C876467",
        "desc": "Thick film current-sense resistor, 1 W",
        "rating": "1 W; 0.22 W at 1.4 A RMS",
        "note": "TMC2209 BRA/BRB sense. 1 %, 1 W, 2512; board "
        "continuous limit is 1.4 A_RMS/axis. JLCPCB extended "
        "part, the 0.11 \u03a9 value the firmware uses.",
    },
    "R_470R": r(
        "470 \u03a9",
        "0603WAF4700T5E",
        "C23179",
        note="WS2812 series resistors: R49 into the on-board status "
        "pixel D10, R66 from D10 out to J20. JLCPCB basic.",
    ),
    "R_1K": r(
        "1 k\u03a9",
        "0603WAF1001T5E",
        "C21190",
        note="Endstop, e-stop sense (R19) and analogue RC series, TMC "
        "UART TX series and output-FET "
        "gate series. JLCPCB basic.",
    ),
    "R_4K7": r(
        "4.7 k\u03a9",
        "0603WAF4701T5E",
        "C23162",
        note="I\u00b2C bus pull-ups (R55/R56) and PGOOD LED ballast "
        "(R60). JLCPCB basic.",
    ),
    "R_5K1": r(
        "5.1 k\u03a9 1 %",
        "0603WAF5101T5E",
        "C23186",
        note="USB-C CC1/CC2 pull-downs. One resistor per CC pin, "
        "never shared. JLCPCB basic.",
    ),
    "R_10K": r(
        "10 k\u03a9",
        "0603WAF1002T5E",
        "C25804",
        note="E-stop, EN, BOOT, ENN, UART-idle, PGOOD and mux-ST "
        "pull-ups; endstop pull-ups; TMC2209 VREF lower leg and "
        "MS1/MS2 address straps; VMOTOR monitor lower leg; "
        "Q1 gate-source and the two "
        "output-FET gate pull-downs. JLCPCB basic.",
    ),
    "R_22K": r(
        "22 k\u03a9",
        "0603WAF2202T5E",
        "C31850",
        note="3V3 rail LED ballast (R63), about 60 \u00b5A. JLCPCB basic.",
    ),
    "R_24K9": r(
        "24.9 k\u03a9 1 %",
        "0603WAF2492T5E",
        "C25962",
        note="LMR33630 FB lower. Datasheet 5.0 V table: "
        "V_OUT = 1.0 \u00d7 (1 + 100 k / 24.9 k). No basic-library "
        "24.9 k\u03a9, so this is an extended part.",
    ),
    "R_33K": r(
        "33 k\u03a9",
        "0603WAF3302T5E",
        "C4216",
        note="TMC2209 VREF top leg and the TPS2116 PR1 lower leg. JLCPCB basic.",
    ),
    "R_47K": r(
        "47 k\u03a9",
        "0603WAF4702T5E",
        "C25819",
        note="5 V rail LED ballast (R62), about 60 \u00b5A. JLCPCB basic.",
    ),
    "R_100K": r(
        "100 k\u03a9",
        "0603WAF1003T5E",
        "C25803",
        note="Buck FB top, buck EN/UVLO lower leg, TPS2116 PR1 top, "
        "the VMOTOR monitor divider into GPIO1, and the three "
        "DIAG pull-downs R51-R53, which stay fitted when a "
        "driver is left off. JLCPCB basic.",
    ),
    "R_470K": r(
        "470 k\u03a9",
        "0603WAF4703T5E",
        "C23178",
        note="VMOTOR rail LED ballast (R61): about 45 \u00b5A at "
        "24 V, 20 \u00b5A at 12 V. JLCPCB basic.",
    ),
    "R_680K": r(
        "680 k\u03a9",
        "0603WAF6803T5E",
        "C25822",
        note="LMR33630 EN/UVLO top. 680 k / 100 k \u2192 ~9.6 V "
        "start, matching a 12-24 V input. Preferred extended: "
        "no feeder-loading fee.",
    ),
    # --------------------------------------------------------- capacitors
    "C_22N": c(
        "22 nF",
        "CL10B223KB8NNNC",
        "C21122",
        "0603",
        "50 V",
        note="TMC2209 charge pump CPO-CPI. Datasheet-fixed value, do "
        "not substitute. JLCPCB basic.",
    ),
    "C_10N": c(
        "10 nF",
        "0603B103K500NT",
        "C57112",
        "0603",
        "16 V",
        mfr="Fenghua",
        note="E0/E1 endstop filters (C48/C49), for fork optical "
        "sensors: with the 10 k pull-up the release edge is "
        "0.1 ms instead of 1 ms, so a ~1 ms pulse still reads. "
        "The node is 3.3 V; 16 V minimum (50 V X7R is the JLCPCB basic part).",
    ),
    "C_220N": c(
        "220 nF",
        "GRM188R71H224KAC4D",
        "C669503",
        "0603",
        "50 V",
        mfr="Murata",
        note="LMR33630 high-frequency input bypass, across VIN and "
        "PGND, so it has to be 50 V. Datasheet-fixed value. The "
        "basic-library 220 nF 0603 is only 25 V.",
    ),
    "C_100N": c(
        "100 nF",
        "CC0603KRX7R9BB104",
        "C14663",
        "0603",
        "50 V",
        mfr="Yageo",
        note="Universal decoupling, the E2-E5 endstop, e-stop sense "
        "and analogue-input RC filters, and C_BOOT. The 50 V "
        "rating is needed only on the VMOTOR side; the other "
        "100 nF capacitors have no voltage constraint but share "
        "this part. JLCPCB basic.",
    ),
    "C_1U16": c(
        "1 \u00b5F",
        "CL10A105KB8NNNC",
        "C15849",
        "0603",
        "16 V",
        desc="MLCC, X5R",
        note="LMR33630 VCC bypass. Datasheet value, directly between "
        "VCC (~5 V) and AGND. 16 V minimum (50 V X5R is the JLCPCB basic part).",
    ),
    "C_4U7": c(
        "4.7 \u00b5F",
        "CL32B475KBJNNNE",
        "C47783",
        "1210",
        "50 V",
        note="TMC2209 5VOUT bypass, at the top of the datasheet's "
        "recommended 2.2-4.7 \u00b5F range. 1210 X7R, 50 V, keeps "
        "its capacitance at 5 V, where an 0603 X5R drops below "
        "the 2.2 \u00b5F minimum.",
    ),
    "C_10U16": c(
        "10 \u00b5F",
        "CL10A106MA8NRNC",
        "C96446",
        "0603",
        "16 V",
        desc="MLCC, X5R",
        note="5 V / 3V3 bulk, ESP32 EN and USB. 16 V minimum "
        "(25 V X5R, \u00b1 20 %, is the JLCPCB basic part). No 0805 capacitors on the board.",
    ),
    "C_10U50": c(
        "10 \u00b5F",
        "GRM32ER71H106KA12L",
        "C77102",
        "1210",
        "50 V",
        mfr="Murata",
        note="VMOTOR and TMC VS ceramic bulk. 50 V part on a "
        "24 V rail loses ~30 % to DC bias - that is budgeted.",
    ),
    "C_22U": c(
        "22 \u00b5F",
        "GRM32ER61C226KE20L",
        "C86051",
        "1210",
        "16 V",
        desc="MLCC, X5R",
        mfr="Murata",
        note="LMR33630 output (4 \u00d7 22 \u00b5F), TPS2116 output "
        "and the RGB head-of-strip reservoir.",
    ),
    "C_22UT": c(
        "22 \u00b5F",
        "T491B226K016AT",
        "C110051",
        "EIA 3528-21 (B case)",
        "16 V",
        desc="Tantalum, 10 % ESR-stable",
        mfr="Kemet",
        note="AMS1117 output. Deliberately tantalum: the LDO loop "
        "wants some ESR and can ring on a pure MLCC.",
    ),
    "C_220U50": c(
        "220 \u00b5F",
        "EEE-FK1H221P",
        "C178549",
        "10 \u00d7 10.2 mm SMD can",
        "50 V",
        desc="Aluminium electrolytic, low ESR, FK series",
        mfr="Panasonic",
        note="The only electrolytic: two on VMOTOR and one per "
        "TMC2209 VS. SMD can, reflow-friendly.",
    ),
    # ------------------------------------------------------------- diodes
    "D_TVS": {
        "value": "SMCJ26A",
        "mfr": "Littelfuse",
        "mpn": "SMCJ26A",
        "lcsc": "C152085",
        "pkg": "DO-214AB (SMC)",
        "desc": "Unidirectional TVS diode, 1500 W",
        "rating": "V_BR 28.9-31.9 V, V_C 42.1 V",
        "note": "D4 is the only input protection device on the board "
        "and does two jobs. Surge clamp: 26 V standoff clears a "
        "24 V rail. Reverse-polarity crowbar: because it is "
        "unidirectional, a backwards input forward-biases it "
        "and it opens F1 - one fuse instead of one board. "
        "Note that the 42.1 V clamp voltage is ABOVE the "
        "TMC2209 32 V and LMR33630 38 V limits, so a sustained "
        "overvoltage is survived only by blowing F1, not by "
        "clamping. Feed this board 12-24 V.",
    },
    "D_SS36": {
        "value": "SS36",
        "mfr": "Vishay",
        "mpn": "SS36-E3/57T",
        "lcsc": "C35722",
        "pkg": "DO-214AB (SMC)",
        "desc": "Schottky rectifier, 60 V / 3 A",
        "rating": "60 V, I_F 3 A",
        "note": "D1/D2 are the OUT1 and OUT2 flybacks, and the only "
        "clamp on either channel: the discrete AO3400A "
        "switches have no internal clamp. D3 sits in series in the "
        "WS2812 5 V feed, behind which D10 and the strip run. "
        "60 V covers the 24 V rail; "
        "using the same part on 5 V means one line item.",
    },
    "D_USBLC6": {
        "value": "USBLC6-2SC6",
        "mfr": "STMicroelectronics",
        "mpn": "USBLC6-2SC6",
        "lcsc": "C7519",
        "pkg": "SOT-23-6",
        "desc": "Dual-line USB ESD protection with V_BUS clamp",
        "rating": "5.25 V working, 15 kV air discharge",
        "note": "Place within 5 mm of J4, D+/D- straight through, no stubs.",
    },
    "D_LEDR": {
        "value": "LED red",
        "mfr": "NationStar",
        "mpn": "NCD0805R1",
        "lcsc": "C84256",
        "pkg": "0805",
        "desc": "Red SMD LED",
        "rating": "0805 red indicator",
        "note": "D5 only: lights when the buck's PGOOD pin is LOW, "
        'i.e. "5 V rail bad". It runs off 5V_BUCK, so it '
        "only lights while the buck is up but out of "
        "regulation; a dead buck leaves it dark. Firmware "
        "status is the on-board pixel D10.",
    },
    "D_LEDG": {
        "value": "LED green",
        "mfr": "KENTO",
        "mpn": "KT-0805G",
        "lcsc": "C2297",
        "pkg": "0805",
        "desc": "Green SMD LED",
        "rating": "0805 green indicator",
        "note": "The three rail indicators only: VMOTOR, 5 V and "
        "3V3. Firmware status is the on-board pixel D10.",
    },
    "D_WS2812": {
        "value": "WS2812B-V5",
        "mfr": "Worldsemi",
        "mpn": "WS2812B-V5",
        "lcsc": "C2761795",
        "pkg": "5050 PLCC4",
        "desc": "RGB LED with integrated controller",
        "rating": "V_DD 3.7-5.3 V, V_IH 2.7 V min",
        "note": "D10, the board status pixel and pixel 0 of the "
        "J20 chain. V5 because its 2.7 V V_IH takes the "
        "ESP32's 3.3 V data; it then re-drives the strip at "
        "its own supply level. Fed from RGB_5V behind D3. "
        "The datasheet needs no decoupling capacitor; "
        "C26 sits on the same rail.",
    },
    # -------------------------------------------------------- transistors
    "Q_AO3400A": {
        "value": "AO3400A",
        "mfr": "Alpha & Omega Semiconductor",
        "mpn": "AO3400A",
        "lcsc": "C20917",
        "pkg": "SOT-23",
        "desc": "N-channel MOSFET, 30 V / 5.7 A, logic level",
        "rating": "V_DS 30 V, V_GS(th) 1.45 V max, R_DS(on) 31 m\u03a9 at 4.5 V",
        "note": "Q1 is the TMC2209 ENN pull-down: its source is "
        "ENN_RTN, so it can only pull the shared ENN low "
        "when DRV_EN is high AND e-stop pole B closes "
        "that return. Q2 and Q3 are the two low-side "
        "output switches (5 V on J18, 24 V on J19), each "
        "with a 1 k gate series and a 10 k gate "
        "pull-down. Note 30 V V_DS on the 24 V channel: "
        "keep D2's flyback loop short. JLCPCB basic "
        "C20917.",
    },
    # --------------------------------------------------------------- ICs
    "U_LMR33630": {
        "value": "LMR33630ADDA",
        "mfr": "Texas Instruments",
        "mpn": "LMR33630ADDAR",
        "lcsc": "C841384",
        "pkg": "SO PowerPAD-8 (DDA)",
        "desc": "36 V, 3 A synchronous buck converter, 400 kHz",
        "rating": "V_IN 3.8-36 V (38 V abs), 3 A",
        "note": "Copy the datasheet layout exactly: C_IN on the "
        "same side, tight VIN-PGND loop, small SW node, "
        "thermal pad to GND. ADDAR is the reel pack of "
        "the same die; JLCPCB C841384.",
    },
    "U_TPS2116": {
        "value": "TPS2116",
        "mfr": "Texas Instruments",
        "mpn": "TPS2116DRLR",
        "lcsc": "C3235557",
        "pkg": "SOT-583 (DRL), 8 pins",
        "desc": "Priority power multiplexer, 2.5 A, low R_ON",
        "rating": "1.6-5.5 V (6 V abs), 2.5 A",
        "note": "VIN1 = buck (priority), VIN2 = USB. Never sees "
        "the motor rail. A FET mux rather than a diode-OR "
        "because it wins twice over: no forward drop, so "
        "5V_SYS stays at a full 5.0 V, and the buck wins "
        "by construction instead of by whichever source "
        "happens to be higher.",
    },
    "U_AMS1117": {
        "value": "AMS1117-3.3",
        "mfr": "Advanced Monolithic Systems",
        "mpn": "AMS1117-3.3",
        "lcsc": "C6186",
        "pkg": "SOT-223",
        "desc": "1 A fixed 3.3 V LDO regulator",
        "rating": "V_IN 15 V abs, 1 A, dropout 1.3 V",
        "note": "0.85 W worst case from 5 V: needs a copper pour "
        "under the tab, not just the footprint. JLCPCB "
        "basic C6186.",
    },
    "U_ESP32": {
        "value": "ESP32-S3-WROOM-1-N16R8",
        "mfr": "Espressif Systems",
        "mpn": "ESP32-S3-WROOM-1-N16R8",
        "lcsc": "C2913202",
        "pkg": "Module 18 \u00d7 25.5 mm",
        "desc": "Wi-Fi + BLE module, 16 MB flash, 8 MB octal PSRAM",
        "rating": "3.0-3.6 V, 500 mA peak",
        "note": "GPIO35/36/37 are consumed by the octal PSRAM. "
        "Antenna must overhang the board edge with "
        "\u2265 15 mm keepout on all layers.",
    },
    "U_TMC2209": {
        "value": "TMC2209-LA-T",
        "mfr": "Analog Devices (Trinamic)",
        "mpn": "TMC2209-LA-T",
        "lcsc": "C2150710",
        "pkg": "QFN-28 5 \u00d7 5 mm, EP",
        "desc": "Stepper driver, 256 microsteps, StealthChop2, UART",
        "rating": "V_VS 4.75-29 V rec (32 V abs), 2.0 A peak",
        "note": "Exposed pad MUST be soldered to GND with "
        "\u2265 16 thermal vias. Address set by "
        "MS1_AD0/MS2_AD1 straps.",
    },
    # ------------------------------------------------------ magnetics etc
    "L_BUCK": {
        "value": "8.2 \u00b5H",
        "mfr": "Bourns",
        "mpn": "SRP1265A-8R2M",
        "lcsc": "C2042528",
        "pkg": "12.75 \u00d7 12.75 \u00d7 6.2 mm shielded",
        "desc": "Power inductor, carbonyl powder core, 15.5 m\u03a9 max",
        "rating": "I_sat 16 A, I_rms 10.5 A",
        "note": "Sized for 3 A output with headroom at 400 kHz; "
        "shielded so it can sit near the ADC island. KiCad "
        "has no footprint for it: Omnimotion:"
        "L_Bourns_SRP1265A is sized to the fitted part as "
        "measured (12.75 mm square, 4.0 \u00d7 3.0 mm "
        "terminals): two 4.4 \u00d7 3.8 mm hand-solder "
        "lands. Check the terminals of any substitute.",
    },
    "F_MAIN": {
        "value": "6.3 A / 125 V",
        "mfr": "Littelfuse",
        "mpn": "015406.3DR",
        "lcsc": "C720203",
        "pkg": "OMNI-BLOK holder, 9.7 \u00d7 5 mm SMD",
        "desc": "Fast-acting cartridge fuse in a replaceable SMD holder",
        "rating": "6.3 A, 125 V AC/DC, 50 A breaking, 9.17 A\u00b2s melting I\u00b2t",
        "note": "6.3 A is the IEC value: the 154 series steps "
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
        "post-trip resistance at 6 A is real loss.",
    },
    "F_USB": {
        "value": "0.5 A hold",
        "mfr": "Littelfuse",
        "mpn": "1206L050/15YR",
        "lcsc": "C151162",
        "pkg": "1206",
        "desc": "PPTC resettable fuse",
        "rating": "0.5 A hold, 1.0 A trip, 15 V",
        "note": "Supports the conservative 500 mA USB-only board budget. "
        "This thermal PTC is not a precision current limiter; "
        "external loads must remain off on USB power.",
    },
    "F_SENSOR": {
        "value": "0.1 A hold",
        "mfr": "Littelfuse",
        "mpn": "1206L010/60WR",
        "lcsc": "C2153714",
        "pkg": "1206",
        "desc": "PPTC resettable fuse",
        "rating": "0.1 A hold, 0.25 A trip, 60 V, 1.5 \u03a9 min",
        "note": "Feeds pin 1 of the six endstop connectors only, so "
        "a pinched hall-sensor cable trips F2 instead of "
        "collapsing 3V3 under the ESP32. Six DRV5033 at "
        "3.6 mA leave 4\u00d7 margin; move up a size if you "
        "fit thirstier sensors. Unused when the endstops are "
        "plain switches.",
    },
    "JMP": {
        "value": "0 \u03a9",
        "mfr": "Uni-Royal",
        "mpn": "0603WAF0000T5E",
        "lcsc": "C21189",
        "pkg": "0603",
        "desc": "Zero-ohm jumper",
        "rating": "1 A",
        "note": "USB shield to GND. JLCPCB basic. Replace with "
        "1 M\u03a9 \u2225 4.7 nF (no voltage constraint) if the "
        "shield must float.",
    },
    "SW_TACT": {
        "value": "Tactile switch",
        "mfr": "C&K",
        "mpn": "RS-282G05A3-SMRT",
        "lcsc": "C221930",
        "pkg": "6.0 \u00d7 3.6 \u00d7 2.5 mm SMD, 2 pins",
        "desc": "SPST-NO tactile switch, 250 gf, gull wing",
        "rating": "12 V / 50 mA, 50 k cycles",
        "note": "SW1 RESET, SW2 BOOT strap. No runtime user "
        'button. Any 2-pin "3 \u00d7 6 \u00d7 2.5 mm" '
        "SMD tactile switch has this outline.",
    },
    # ------------------------------------------------------- connectors
    "J_BARREL": {
        "value": "DC-005 5.5/2.1",
        "mfr": "Kycon",
        "mpn": "KLDX-0202-AC",
        "lcsc": "C18716418",
        "pkg": "THT right-angle barrel jack",
        "desc": "DC power jack, mates standard 5.5 / 2.1 mm plugs",
        "rating": "24 Vdc / 3.5 A, 2.0 mm centre pin",
        "note": "Through-hole jack; its normally-closed switch "
        "contact (pin 3) is unused. 3.5 A is its rating - "
        "use J2 for anything above that, including a full "
        "three-motor load. The footprint is drawn for this "
        "jack.",
    },
    "J_SCREW2": {
        "value": "2P 2.54 mm",
        "mfr": "Phoenix Contact",
        "mpn": "1725656",
        "lcsc": "C3029316",
        "pkg": "2.54 mm, 2 pos",
        "desc": "PCB screw terminal block, tension sleeve",
        "rating": "160 V / 6 A, 0.14-0.5 mm\u00b2 (26-20 AWG)",
        "note": "J2 DC input, J18 (5 V) and J19 (24 V) outputs. "
        "6 A makes J2 the input ceiling, just under F1's "
        "6.3 A; a three-motor load at 12-24 V draws well "
        "under that. 0.5 mm\u00b2 (20 AWG) is the largest "
        "wire it takes.",
    },
    "J_SCREW3": {
        "value": "3P 2.54 mm",
        "mfr": "Phoenix Contact",
        "mpn": "1725669",
        "lcsc": "C5288763",
        "pkg": "2.54 mm, 3 pos",
        "desc": "PCB screw terminal block, tension sleeve",
        "rating": "160 V / 6 A, 0.14-0.5 mm\u00b2 (26-20 AWG)",
        "note": "J20 addressable RGB strip (+5 V / DATA / GND).",
    },
    "J_SCREW4": {
        "value": "4P 2.54 mm",
        "mfr": "Phoenix Contact",
        "mpn": "1725672",
        "lcsc": "C3816889",
        "pkg": "2.54 mm, 4 pos",
        "desc": "PCB screw terminal block, tension sleeve",
        "rating": "160 V / 6 A, 0.14-0.5 mm\u00b2 (26-20 AWG)",
        "note": "J3 2-pole e-stop (A1/A2 to firmware, B1/B2 in the ENN return), J21 auxiliary power take-off.",
    },
    "J_USBC": {
        "value": "USB-C 2.0",
        "mfr": "GCT",
        "mpn": "USB4105-GF-A",
        "lcsc": "C3020560",
        "pkg": "16-pin SMD + THT hold-down",
        "desc": "USB Type-C receptacle, USB 2.0, 16 position",
        "rating": "5 A power contacts, 30 V",
        "note": "Mid-mount tabs must be soldered; the shield is the "
        "mechanical anchor. JLCPCB C3020560.",
    },
    "J_HDR3": {
        "value": "3P 2.54 mm header",
        "mfr": "XFCN",
        "mpn": "PZ254V-11-03P",
        "lcsc": "C2937625",
        "pkg": "2.54 mm THT, 1\u00d73 vertical",
        "desc": "Pin header, single row, 1\u00d73",
        "rating": "2.54 mm, tin",
        "note": "J11-J16 endstops (3V3 / GND / SIG) and J17 analogue "
        "in. Through-hole, so a yanked sensor cable lifts the "
        "header rather than a pad.",
    },
    "J_HDR4": {
        "value": "4P 2.54 mm header",
        "mfr": "XFCN",
        "mpn": "PZ254V-11-04P",
        "lcsc": "C492403",
        "pkg": "2.54 mm THT, 1\u00d74 vertical",
        "desc": "Pin header, single row, mates a 1\u00d74 Dupont housing",
        "rating": "2.54 mm, tin",
        "note": "J5 debug UART, J6 OLED, J7 I\u00b2C expansion "
        "(3V3 / GND / SDA / SCL) and the motor headers J8-J10 "
        "(A+ A- B+ B-). Unkeyed: mark pin 1 on a motor "
        "housing, and never plug or unplug a motor with the "
        "board powered - that kills TMC2209s.",
    },
    "TP_PAD": {
        "value": "test pad",
        "desc": "1 mm exposed pad, no component",
        "mfr": "",
        "mpn": "",
        "pkg": "",
        "rating": "",
        "lcsc": "",
        "note": "Test points. Bare 1 mm pads with 2 mm keepout; probe "
        "rings are optional (Keystone 5015 fits if you want a "
        "loop).",
    },
}

# designator prefix -> raw schematic value -> library key, in BOM line order
VALUE_MAP = {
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


# The KiCad footprint each part needs; a tuple when the line covers several
# sizes. check_kicad.py holds the PCB to this, and gen_footprint_sheet.py
# draws it.
R0603 = "Resistor_SMD:R_0603_1608Metric"
C0603 = "Capacitor_SMD:C_0603_1608Metric"
MPT = (
    "TerminalBlock_Phoenix:TerminalBlock_Phoenix_MPT-0,5-{0}-2.54_1x0{0}"
    "_P2.54mm_Horizontal"
)
FOOTPRINT = {
    "R_0R11": "Resistor_SMD:R_2512_6332Metric",
    "R_470R": R0603,
    "R_1K": R0603,
    "R_4K7": R0603,
    "R_5K1": R0603,
    "R_10K": R0603,
    "R_22K": R0603,
    "R_24K9": R0603,
    "R_33K": R0603,
    "R_47K": R0603,
    "R_100K": R0603,
    "R_470K": R0603,
    "R_680K": R0603,
    "JMP": R0603,
    "C_22N": C0603,
    "C_10N": C0603,
    "C_220N": C0603,
    "C_100N": C0603,
    "C_1U16": C0603,
    "C_4U7": "Capacitor_SMD:C_1210_3225Metric",
    "C_10U16": C0603,
    "C_10U50": "Capacitor_SMD:C_1210_3225Metric",
    "C_22U": "Capacitor_SMD:C_1210_3225Metric",
    "C_22UT": "Capacitor_Tantalum_SMD:CP_EIA-3528-21_Kemet-B_HandSolder",
    "C_220U50": "Capacitor_SMD:CP_Elec_10x10.5",
    "D_TVS": "Diode_SMD:D_SMC",
    "D_SS36": "Diode_SMD:D_SMC",
    "D_USBLC6": "Package_TO_SOT_SMD:SOT-23-6_Handsoldering",
    "D_WS2812": "LED_SMD:LED_WS2812B_PLCC4_5.0x5.0mm_P3.2mm",
    "D_LEDR": "LED_SMD:LED_0805_2012Metric",
    "D_LEDG": "LED_SMD:LED_0805_2012Metric",
    "Q_AO3400A": "Package_TO_SOT_SMD:SOT-23",
    "U_LMR33630": "Omnimotion:LMR33630_HSOP8_ThermalVias_9",
    "U_TPS2116": "Package_TO_SOT_SMD:SOT-583-8",
    "U_AMS1117": "Package_TO_SOT_SMD:SOT-223-3_TabPin2",
    "U_ESP32": "RF_Module:ESP32-S3-WROOM-1",
    "U_TMC2209": "Omnimotion:TMC2209_VQFN28_ThermalVias_0.3mm",
    "L_BUCK": "Omnimotion:L_Bourns_SRP1265A",
    "F_MAIN": "Fuse:Fuseholder_Littelfuse_Nano2_154x",
    "F_USB": "Fuse:Fuse_1206_3216Metric",
    "F_SENSOR": "Fuse:Fuse_1206_3216Metric",
    "SW_TACT": "Button_Switch_SMD:SW_SPST_CK_RS282G05A3",
    "J_BARREL": "Connector_BarrelJack:BarrelJack_Kycon_KLDX-0202-xC_Horizontal",
    "J_SCREW2": MPT.format(2),
    "J_SCREW3": MPT.format(3),
    "J_SCREW4": MPT.format(4),
    "J_USBC": "Omnimotion:USB_C_Receptacle_GCT_USB4105-xx-A_16P_TopMnt_Horizontal",
    "J_HDR3": "Connector_PinHeader_2.54mm:PinHeader_1x03_P2.54mm_Vertical",
    "J_HDR4": "Connector_PinHeader_2.54mm:PinHeader_1x04_P2.54mm_Vertical",
    "TP_PAD": "TestPoint:TestPoint_Pad_D1.0mm",
}


def footprints(key):
    fp = FOOTPRINT[key]
    return (fp,) if isinstance(fp, str) else fp


HEADER = [
    "Item",
    "Qty",
    "References",
    "Value",
    "Description",
    "Manufacturer",
    "Manufacturer P/N",
    "Package",
    "Footprint",
    "Rating verified against datasheet",
    "Sheet",
    "LCSC",
    "JLCPCB",
    "Notes / why this part",
]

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
        "MH1-MH4",
        4,
        "M3",
        "M3 mounting holes, 6.5 mm keepout",
        ("Plated and tied to GND; the chassis is the EMI return for the motor cables."),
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

OUT = os.path.join(kicadlib.HW, "generated", "omnimotion_BOM.csv")
JLCPCB_OUT = os.path.join(kicadlib.HW, "generated", "omnimotion_JLCPCB_BOM.csv")


def split(ref):
    m = re.fullmatch(r"([A-Z]+)(\d+)", ref)
    if not m:
        raise SystemExit(f"malformed reference designator {ref!r}")
    return m.group(1), int(m.group(2))


def placed(root=kicadlib.SCH):
    """{ref: (value, sheet number)} of every part on the schematic but the
    mounting holes, which EXTRA lists. The root sheet is sheet 1."""
    parts, _, _ = kicadlib.schematic(root)
    return {
        ref: (p["value"], int(p["sheet"][:2]) if p["sheet"][:2].isdigit() else 1)
        for ref, p in parts.items()
        if not ref.startswith("MH")
    }


def lines():
    """The BOM rows, in HEADER order, and the placed references."""
    parts = [(ref, val, sheet) for ref, (val, sheet) in placed().items()]

    groups = {}
    unknown = []
    unrated = []
    for ref, val, sheet in parts:
        pre = split(ref)[0]
        key = VALUE_MAP.get(pre, {}).get(val)
        if key is None:
            unknown.append((ref, val))
            continue
        if pre == "C" and LIB[key]["rating"] not in val:
            unrated.append((ref, val))
        e = groups.setdefault((pre, key), {"refs": [], "sheets": set()})
        e["refs"].append(ref)
        e["sheets"].add(sheet)
    if unknown:
        raise SystemExit(f"unmapped values: {sorted(unknown)!r}")
    if unrated:
        raise SystemExit(
            f"capacitor values without their voltage rating: {sorted(unrated)!r}"
        )

    rows = []
    for pre in VALUE_MAP:
        keys = sorted(
            (k for p, k in groups if p == pre),
            key=lambda k: min(split(r)[1] for r in groups[pre, k]["refs"]),
        )
        for k in keys:
            p, e = LIB[k], groups[pre, k]
            refs = sorted(e["refs"], key=split)
            lcsc = p["lcsc"]
            url = (
                "https://jlcpcb.com/parts/componentSearch?searchTxt=" + lcsc
                if lcsc
                else ""
            )
            rows.append(
                [
                    len(rows) + 1,
                    len(refs),
                    " ".join(refs),
                    p["value"],
                    p["desc"],
                    p["mfr"],
                    p["mpn"],
                    p["pkg"],
                    " / ".join(footprints(k)),
                    p["rating"],
                    ",".join(str(s) for s in sorted(e["sheets"])),
                    lcsc,
                    url,
                    p["note"],
                ]
            )
    for refs, qty, value, desc, note in EXTRA:
        rows.append(
            [
                len(rows) + 1,
                qty,
                refs,
                value,
                desc,
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                note,
            ]
        )
    return rows, [ref for ref, _, _ in parts]


def jlcpcb_csv():
    """The assembly BOM: one row per orderable part, LCSC code included.

    Columns, in order, with no header row: Comment, Designator, Footprint,
    LCSC Part #. Test pads and the extra lines (the board, the mounting holes,
    the optional heatsinks) have no LCSC code, so they are left out.
    """
    buf = io.StringIO()
    w = csv.writer(buf, lineterminator="\n")
    for row in lines()[0]:
        lcsc = row[HEADER.index("LCSC")]
        if not lcsc:
            continue
        w.writerow(
            [
                row[HEADER.index("Value")],
                row[HEADER.index("References")].replace(" ", ","),
                row[HEADER.index("Package")],
                lcsc,
            ]
        )
    return buf.getvalue()


def main():
    rows, refs = lines()
    buf = io.StringIO()
    w = csv.writer(buf, lineterminator="\n")
    w.writerow(HEADER)
    w.writerows(rows)
    kicadlib.emit(OUT, buf.getvalue())
    kicadlib.emit(JLCPCB_OUT, jlcpcb_csv())

    pads = sum(1 for ref in refs if split(ref)[0] == "TP")
    print(f"{len(rows)} BOM lines, {len(refs) - pads} placed parts, {pads} test pads")


if __name__ == "__main__":
    main()
