"""Omnimotion Lite: what its schematic values are, and why each part is there."""

TITLE = "Omnimotion Lite Rev A"

# designator prefix -> raw schematic value -> key in scripts/parts.py, in BOM line order
VALUES = {
    "U": {
        "LMR33630ADDA": "U_LMR33630",
        "AMS1117-3.3": "U_AMS1117",
        "ESP32-S3-WROOM-1-N8": "U_ESP32_N8",
        "TMC2209-LA-T": "U_TMC2209",
    },
    "Q": {"AO3400A": "Q_AO3400A"},
    "D": {
        "SMCJ26A": "D_TVS",
        "SS34": "D_SS34",
        "B5819W": "D_B5819W",
        "USBLC6-2SC6": "D_USBLC6",
        "WS2812B": "D_WS2812B",
        "green, 3V3": "D_LEDG",
    },
    "L": {"8.2 µH 8 A": "L_FXL1040"},
    "F": {"5 A slow": "F_2410"},
    "R": {
        "0.11 1 W": "R_0R11",
        "470": "R_470R",
        "1 k": "R_1K",
        "5.1 k": "R_5K1",
        "10 k": "R_10K",
        "24.9 k": "R_24K9",
        "33 k": "R_33K",
        "100 k": "R_100K",
        "680 k": "R_680K",
    },
    "C": {
        "22 nF 50 V": "C_22N",
        "100 nF 50 V": "C_100N",
        "220 nF 50 V": "C_220N",
        "1 µF 16 V": "C_1U16",
        "4.7 µF 50 V": "C_4U7",
        "10 µF 16 V": "C_10U16",
        "10 µF 50 V": "C_10U50",
        "22 µF 25 V": "C_22U25",
        "22 µF 16 V tantalum": "C_22UT",
        "220 µF 50 V": "C_220U50",
    },
    "J": {
        "DC IN 12-24 V": "J_SCREW2",
        "M0 motor": "J_HDR4",
        "M1 motor": "J_HDR4",
        "LED STRIP": "J_HDR3",
        "USB-C": "J_USBC_HRO",
        "microSD": "J_MICROSD",
    },
    "TP": dict.fromkeys(["VIN", "5V", "3V3", "GND", "EN", "IO0", "TX", "RX"], "TP_PAD"),
}

NOTES = {
    "U_LMR33630": "12-24 V to 5 V. C_IN stays beside VIN and PGND; the pad under it is GND.",
    "U_AMS1117": "3.3 V for the ESP32, the microSD card and the driver logic.",
    "U_ESP32_N8": "8 MB of flash and no PSRAM: patterns live on the microSD card.",
    "U_TMC2209": "The exposed pad must be soldered to GND.",
    "Q_AO3400A": "Pulls the drivers' shared ENN low while DRV_EN is high.",
    "D_TVS": (
        "Clamps surges, and opens F1 when the input is reversed. Its 42.1 V clamp is above "
        "the TMC2209's 32 V limit, so it does not protect against a sustained overvoltage."
    ),
    "D_SS34": "In series with the 5 V feed of D5 and the LED strip.",
    "D_B5819W": "D6 and D7 feed the 3.3 V regulator from the buck or from USB.",
    "D_USBLC6": "USB data lines and VBUS.",
    "D_WS2812B": "Status pixel, and pixel 0 of the LED strip on J4.",
    "D_LEDG": "Lit when 3V3 is up.",
    "L_FXL1040": "Buck inductor.",
    "F_2410": "Soldered input fuse. It is not replaceable without an iron.",
    "R_0R11": "TMC2209 current sense: the value the firmware uses.",
    "R_470R": "In series with the data line, into D5 and out to J4.",
    "R_1K": "TMC2209 UART TX.",
    "R_5K1": "USB-C CC1 and CC2, one each.",
    "R_10K": (
        "Pull-ups of EN, IO0, ENN, the driver UART and the microSD lines; DRV_EN pull-down; "
        "VREF and VMOTOR monitor lower legs; LED ballast."
    ),
    "R_24K9": "Buck feedback, lower leg: 1.0 V × (1 + 100 k / 24.9 k) = 5.0 V.",
    "R_33K": "TMC2209 VREF, top leg.",
    "R_100K": "Buck feedback top leg, buck EN lower leg, VMOTOR monitor top leg.",
    "R_680K": "Buck EN, top leg: starts at about 9.6 V.",
    "C_22N": "TMC2209 charge pump, CPO to CPI. Do not substitute.",
    "C_100N": "Decoupling, TMC2209 VCP, buck BOOT and VMOTOR monitor filter.",
    "C_220N": "Buck input bypass, across VIN and PGND.",
    "C_1U16": "Buck VCC (C22) and the ESP32's EN delay (C34).",
    "C_4U7": "TMC2209 5VOUT.",
    "C_10U16": "3.3 V regulator input and 3V3 bulk.",
    "C_10U50": "VMOTOR at the drivers and at the buck.",
    "C_22U25": "Buck output (C24-C27) and LED strip supply (C31).",
    "C_22UT": "3.3 V regulator output. Tantalum: the regulator needs its ESR.",
    "C_220U50": "VMOTOR bulk: one per driver, one at the input.",
    "J_SCREW2": "J1, DC input. 6 A.",
    "J_HDR3": "J4, LED strip: 5 V, data, GND.",
    "J_HDR4": "J2 and J3, motors. Never plug or unplug a motor with the board powered.",
    "J_USBC_HRO": "Data, and power for the 3.3 V logic only.",
    "J_MICROSD": "Push-pull slot.",
    "TP_PAD": "Bare 1 mm pads.",
}

# Not drawn on the schematic: (references, qty, value, description, note)
EXTRA = [("PCB", 1, "Rev A", "4-layer FR-4, 64 × 57 mm", "")]

# Parts whose land here differs from the one in scripts/parts.py
FOOTPRINTS = {"D_USBLC6": "Package_TO_SOT_SMD:SOT-23-6"}

# Two-pad parts joined to the GND fills without thermal spokes, for tools/pcb.py relief
SOLID = {
    *("F1", "D1", "L1", "R1", "R2", "R5", "R6"),
    *("C1", "C3", "C7", "C9", "C11", "C15", "C17", "C18", "C19", "C20", "C21"),
    *("C24", "C25", "C26", "C27", "C31"),
}

# Things to look at on the printed footprint sheet, keyed by manufacturer P/N. "!" notes
# are problems, the rest are reminders.
SHEET_NOTES = {}
