"""Omnimotion: the assembly and bring-up sections, in solder order."""

POWER_RULES = [
    (
        "Power off before every solder or rework. Check for shorts with the "
        "multimeter before each first power-up of a section."
    ),
    (
        "Power from a bench supply with its current limit set, 0.3 A to start. "
        "Use 12 V for every test in this guide."
    ),
    (
        "Never connect or disconnect a motor while powered. The motor headers are "
        "unkeyed: mark pin 1 on the board and on each housing."
    ),
    "Fuse F1 goes in only in section 1, after the short check.",
    (
        "Section 0 first: the six hot plate parts, all in one reflow, before any "
        "iron work."
    ),
    (
        "In every other section, solder the parts in the order of the table: "
        "parts with hidden or crowded pads first (L1 before the capacitors "
        "around it), then low parts before tall ones, connectors last."
    ),
]

TOOLS = [
    "Soldering iron with a fine tip, flux, tweezers, magnifier.",
    (
        "Hot plate, solder paste (HXP-602, Sn64.7 Bi35 Ag0.3, melts at 172 °C) "
        "for section 0: U1, U2, U3, U4, U5, U7. Their pads cannot be reached "
        "with an iron. A thermocouple or IR thermometer to read the board "
        "temperature."
    ),
    (
        "Multimeter (continuity, DC volts, resistance). Oscilloscope for the buck "
        "check in section 2."
    ),
    "Bench supply with a current limit, 12 V.",
    (
        "Data-capable USB-C cable, and a computer with the ESP toolchain "
        "(software/README.md)."
    ),
    (
        "Printed footprint sheet (generated/omnimotion_footprints.pdf) for pin 1 "
        "and polarity of each part."
    ),
]

# Parts that cannot be soldered with an iron: exposed pads or hidden pads.
HOT_PLATE = "U1 U2 U3 U4 U5 U7"

# Each section: steps (parts in the order they are soldered, with how), the
# bare test pads it probes, what must work first, tests and stop conditions.
# steps = [(refs, how), ...]. Every placed part is in exactly one step of one
# section; the script stops otherwise.
SECTIONS = [
    {
        "title": "Hot plate parts first",
        "tps": "",
        "needs": "Nothing. Read this page before the first iron touch.",
        "side": [
            (
                "<b>Do this before anything else.</b> These six parts have pads "
                "an iron cannot reach, and once the terminals, cans and headers "
                "are on, the board no longer lies flat on a hot plate. Paste "
                "all six, place them, reflow <b>once</b>, let the board cool, "
                "then inspect with a magnifier. Everything else is soldered "
                "with the iron, section by section."
            ),
        ],
        "intro": [
            (
                "<b>Paste HXP-602: Sn64.7 Bi35 Ag0.3, lead-free, melts at "
                "172 &deg;C.</b>"
                '<ol class="plain">'
                "<li>Syringe at room temperature. A small dot on each pad, and a "
                "thin layer on the exposed pads of U4 and U1-U3. Too much paste "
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
                "iron-solder next to one of the six."
            ),
        ],
        "steps": [
            (
                "U4",
                (
                    "Pin 1 (dot) next to the GND pad at the end of the VIN, "
                    "EN, PG column. <b>The exposed pad is AGND and must be "
                    "soldered.</b> Its holes are plugged, so only paste and "
                    "heat reach it. Without it TP2 sits near 0.7 V and the "
                    "supply draws under 1 mA."
                ),
            ),
            ("U5", ("0.5 mm pitch. Pin 1 as on the footprints sheet. Little paste.")),
            (
                "U1 U2 U3",
                (
                    "Pin 1 dot as on the footprints sheet. Thin layer "
                    "of paste on the exposed pad (ground). The chip "
                    "must sit flat."
                ),
            ),
            (
                "U7",
                (
                    "The antenna end overhangs the board edge. Paste on "
                    "every edge pad and on the ground pad."
                ),
            ),
        ],
        "test": [
            (
                "Before: check the PCB, pads clean, no scratches in the copper, "
                "no damaged mask."
            ),
            (
                "Before: lay out the parts and check each BOM line (quantity, "
                "value, package) against generated/omnimotion_BOM.csv."
            ),
            (
                "After the reflow, with a magnifier: every part sits flat, no "
                "tilt, no bridges between pins, the solder is shiny. Look at "
                "U1-U3, U4, U5 pin by pin and at the edge pads of U7."
            ),
            (
                "Power off, nothing connected: U4 pin 1 (PGND) to board GND reads "
                "about <b>0 &Omega;</b>."
            ),
        ],
        "stop": [
            (
                "A damaged pad. Stop and check with the designer before "
                "soldering the parts that use it."
            ),
            (
                "A part that sits tilted or floats on its pads. A tilted U4 or "
                "U1-U3 means the exposed pad did not wet: lift the part, clean "
                "the pads, and redo it."
            ),
        ],
    },
    {
        "title": "Input power (VMOTOR)",
        "tps": "TP1 TP5 TP6",
        "needs": "Section 0.",
        "steps": [
            (
                "R42 R63 R64 C38 C58",
                (
                    "Small parts first. R63 and R64 are the VMOTOR "
                    "divider. These pads sit 1 to 1.5 mm from "
                    "the ESP32 module: use a fine tip."
                ),
            ),
            ("D8", "Green LED. Anode toward R42, cathode to GND."),
            ("C42", "Ceramic, no polarity."),
            (
                "D1",
                (
                    "SMCJ26A. Band (cathode) toward VMOTOR, the J1/J2 side. "
                    "Fit it before the cans, which are close to it."
                ),
            ),
            ("F1", "Fuse holder only. Leave the 6.3 A fuse out until test 2."),
            ("C25 C26", ("220 µF cans, the tallest SMD parts. + mark toward VMOTOR.")),
            (
                "J1 J2",
                ("Through-hole, last. Seat each flat on the board before soldering."),
            ),
        ],
        "test": [
            (
                "Power off. Multimeter from VMOTOR (TP1) to GND (TP5): high "
                "resistance, rising as C26 and C25 charge. Not near <b>0 Ω</b>."
            ),
            "Insert the 6.3 A fuse F1.",
            (
                "Bench supply 12 V, current limit 0.3 A, into J2 (observe the + and "
                "− marks)."
            ),
            "TP1 reads within <b>0.1 V</b> of the supply voltage.",
            "D8 (green) lights.",
            (
                "Supply current stays in the <b>low milliamps</b>. Only D8 and the "
                "R63/R64 divider draw current."
            ),
            (
                "VMON (junction of R63 and R64; probe the R64 pad) reads about "
                "<b>1.1 V at 12 V</b> (2.18 V at 24 V)."
            ),
            "Power off. D1, C26 and F1 are cool.",
        ],
        "stop": [
            (
                "Current limit reached, or the fuse opens (check for a short "
                "before replacing it)."
            ),
            "TP1 well below the supply voltage.",
            "D1 or the bulk caps get warm.",
        ],
    },
    {
        "title": "5 V buck converter",
        "tps": "TP2",
        "needs": "Sections 0 and 1.",
        "steps": [
            (
                "L1",
                (
                    "8.2 µH, no polarity. <b>First, before any capacitor.</b> "
                    "Its pads are 0.7 mm from C39 and C40 and 1 mm from "
                    "C44-C46, so they are hard to reach once those are on. "
                    "Flux, a wide tip, and heat each terminal until a fillet "
                    "shows."
                ),
            ),
            (
                "R41 R45 R46 R47 R48 R49",
                (
                    "Small parts. R45 and R46 set the UVLO, R49 "
                    "and R48 the output voltage. Check the "
                    "values."
                ),
            ),
            (
                "C37 C39 C40 C49",
                ("Ceramics, no polarity. C39 (VCC) and C40 (BOOT) sit right at U4."),
            ),
            ("D7", "Red LED. Cathode toward U4 (PGOOD pin), anode toward R41."),
            ("C36 C41", "1210, 50 V, no polarity."),
            ("C43 C44 C45 C46", "1210, the buck output. No polarity."),
        ],
        "test": [
            (
                "Power off. VMOTOR to GND: still high resistance, no short from U4, "
                "C41 or C36. U4 pin 1 (PGND) to board GND: about 0 &Omega;."
            ),
            (
                "12 V, current limit 0.3 A, no load on 5V_BUCK. TP2 reads "
                "<b>5.0 V within 2 %</b> (4.90-5.10 V)."
            ),
            "D7 (red) is <b>off</b> once the buck has started.",
            (
                "Scope on TP2 with a short ground lead: ripple is visible, but "
                "there is <b>no sustained ringing</b> on the switching edges. The "
                "design asks for this before any driver is fitted."
            ),
            "After 2 minutes: U4 and L1 are no more than warm.",
            "Power off.",
        ],
        "stop": [
            "TP2 outside 4.90-5.10 V.",
            (
                "TP2 stuck near 0.7 V with the supply under 1 mA: the "
                "exposed pad of U4 is not soldered. Redo U4 (section 0)."
            ),
            "D7 stays lit.",
            "Sustained ringing on TP2, or U4 hot to touch.",
        ],
    },
    {
        "title": "5 V priority mux, USB power and 3.3 V regulator",
        "tps": "TP3 TP4 TP15",
        "needs": "Section 2.",
        "steps": [
            (
                "U6",
                (
                    "AMS1117-3.3, SOT-223. <b>First:</b> C47, C51 and C52 are "
                    "within 0.8 mm of its pads. The tab is 3V3: its copper "
                    "pour must be there. Flux, tack one pin, then the tab."
                ),
            ),
            ("F3", "PPTC 1206, no polarity. Fit it before C53, next to it."),
            ("R39 R40 R43 R44 R50 R51 R52 JP1", ("Small parts. JP1 is a 0 Ω link.")),
            ("C47 C48 C51 C53 C54 C55", "Ceramics, no polarity."),
            ("C50", "1210, no polarity. It is 0.35 mm from C55 and U5."),
            ("D9 D10", "Green LEDs. Anode toward R43 and R44."),
            ("C52", "Tantalum: the + end (marked) to the +3V3 pad."),
            (
                "J4",
                (
                    "USB-C, last. Its tabs are through-board joints. The "
                    "front lip sits flush with the board edge."
                ),
            ),
        ],
        "test": [
            "12 V on J2, USB unplugged. TP3 (5V_SYS) reads <b>5.0 V</b>.",
            "TP4 (+3V3) reads <b>3.3 V</b>.",
            "D9 and D10 are lit.",
            (
                "Unplug the supply. Plug the USB cable into J4. TP3 still reads "
                "5.0 V, and TP15 (mux ST output) goes <b>LOW</b>: the mux reports "
                "it is running on USB."
            ),
            "Unplug USB. Power off.",
        ],
        "stop": [
            "TP3 or TP4 not at its value.",
            "TP15 stays high on USB.",
            "U5 or U6 hot to touch.",
        ],
    },
    {
        "title": "ESP32-S3 module, USB data, boot and reset, headers",
        "tps": "TP7 TP8 TP11 TP12",
        "needs": "Section 3 (3V3 and USB power working).",
        "steps": [
            (
                "R56 R60 R61 R62",
                (
                    "Small parts. The module is already on the "
                    "board, 1 to 2 mm away: use a fine tip."
                ),
            ),
            ("C56 C57 C59 C60 C61 C62", "Ceramics, no polarity."),
            (
                "D6",
                (
                    "USBLC6-2, SOT-23-6, next to J4. Check the pin 1 mark on "
                    "the footprints sheet."
                ),
            ),
            ("SW1 SW2", "SW1 is RESET, SW2 is BOOT."),
            (
                "J5 J6 J7",
                ("1×4 headers, last. The 1×3 headers for J11-J17 are section 6."),
            ),
        ],
        "test": [
            (
                "Power off. Magnifier check: no bridges on U7, D6, SW1 or SW2. "
                "Resistance from TP4 (3V3) to TP5 (GND) is not near <b>0 Ω</b>."
            ),
            "USB-C cable only, to the computer (no barrel). TP4 reads 3.3 V.",
            (
                "In a terminal: <code>espflash board-info --port "
                "/dev/ttyACM0</code>. Expect ESP32-S3, 16 MB flash, 8 MB "
                "PSRAM. This tests the module, the USB data lines and the boot "
                "strap together."
            ),
            (
                "Hold SW2 (BOOT), tap SW1 (RESET), release SW2. board-info still "
                "answers."
            ),
            (
                "Flash the check example (commands below). Its report appears in "
                "the terminal. At this stage: the power line warns 'USB only' on "
                "USB alone, or shows the bulk voltage on the barrel supply. No "
                "endstop reads "
                "'held low'. The drivers read 'silent' or 'not checked'."
            ),
            (
                "Optional: test J5 through the USB serial bridge "
                "(crates/usb-serial-bridge/README.md)."
            ),
        ],
        "commands": [
            "cd software/firmware",
            "source ~/export-esp.sh",
            "export OMNIMOTION_WIFI_SSID='network'",
            "export OMNIMOTION_WIFI_PASSWORD='password'",
            "export OMNIMOTION_OTA_TOKEN='change-me'",
            "cargo run --release --example check",
        ],
        "stop": [
            (
                "board-info cannot connect: check the BOOT and RESET buttons, then "
                "inspect the pads of U7 and D6."
            ),
            "U7 or U4 hot to touch.",
            "Any power, 3V3 or USB line in the report that fails.",
        ],
    },
    {
        "title": "Driver enable",
        "tps": "",
        "needs": "Section 4 (the MCU is fitted; it does not need to run).",
        "steps": [
            ("R19 R20", "Small parts."),
            ("Q1", ("AO3400A, SOT-23: check the pinout on the footprints sheet.")),
        ],
        "test": [
            "12 V on J2, limit 0.3 A.",
            (
                "Press and hold SW1 (MCU in reset). Probe the free pad of R20 (not "
                "the 3V3 pad): it reads <b>3.3 V</b>, drivers disabled."
            ),
            (
                "The enable itself is tested with firmware that drives DRV_EN high "
                "(design step 6): DRV_ENN falls to 0 V. Leave this item open until "
                "then."
            ),
            "Power off.",
        ],
        "stop": [
            "DRV_ENN low while SW1 holds reset (Q1 leaking, or R19 missing).",
        ],
    },
    {
        "title": "Endstop inputs and sensor supply",
        "tps": "",
        "needs": "Section 4 (3V3 working).",
        "steps": [
            (
                "F2",
                (
                    "PPTC 0.1 A, 1206, no polarity. <b>First:</b> C35 is 0.6 mm "
                    "from its pads."
                ),
            ),
            ("R26-R38", "Small parts, 0603."),
            ("C28 C29", "10 nF 50 V, for E0 and E1."),
            ("C30-C34", "100 nF 50 V."),
            ("C35", "10 µF 25 V, sensor supply."),
            ("J11-J17", ("Seven 1×3 headers, last. Solder them with the board flat.")),
        ],
        "test": [
            "12 V on J2 (or USB). C35 pad (3V3_SNS) reads <b>3.3 V</b>.",
            (
                "On each endstop connector J11-J16, pin 1 is 3V3 and pin 2 is GND. "
                "Pin 3 (SIG) reads about <b>3.3 V</b> with nothing connected."
            ),
            (
                "Short SIG to GND (pin 2) with a jumper, one connector at a time: "
                "SIG reads <b>0 V</b>."
            ),
            (
                "J17 (analogue): pin 1 reads 3.3 V and pin 2 reads 0 V. Pin 3 (AIN) "
                "has no pull-up, so it has no idle level to check. Leave it for the "
                "sensor."
            ),
            (
                "Set the wired endstops in the check example: in examples/check.rs, "
                "replace Config::default() with Config { endstops: [...], "
                "..Config::default() } and give each wired E0-E5 its kind (Switch "
                "or Hall). Reflash check. A shorted endstop shows as a warning "
                "('triggered at rest'); the others show idle."
            ),
            "Power off.",
        ],
        "stop": [
            ("Pin 1 not at 3.3 V (a short on the rail: check F2 and the connector)."),
            "An idle SIG reads low.",
            "Any SIG pin at 5 V or 24 V: stop. Sensors are 3.3 V only.",
        ],
    },
    {
        "title": "Shared UART bus and axis M0 (first driver)",
        "tps": "TP9 TP10 TP14",
        "needs": "Sections 5 and 6 (enable chain and endstops tested).",
        "steps": [
            (
                "R1 R2",
                (
                    "0.11 Ω, 2512 sense resistors. <b>First:</b> wide "
                    "pads, 0.5 mm from U1 and C2."
                ),
            ),
            (
                "R3 R4 R5 R6 R54 R55 R57",
                (
                    "Small parts. R55 and R54 are "
                    "the shared UART bus, fitted "
                    "here once: M1 and M2 use them. "
                    "R55, R54 and R57 are 1 mm from "
                    "the ESP32 module: fine tip."
                ),
            ),
            ("C1 C3-C7", "Ceramics, no polarity. C6 is the 5 V pad."),
            ("C2", "1210, 50 V, no polarity."),
            ("C8", "220 µF can: + toward VMOTOR."),
            ("J8", "Motor header, last. Mark pin 1."),
        ],
        "test": [
            (
                "Power off. VMOTOR to GND still high resistance. Each sense resistor "
                "(R2, R1) reads about <b>0.11 Ω</b> across its pads."
            ),
            (
                "12 V on J2, limit 0.3 A, no motor. The driver's 5 V pad (C6, "
                "M0_5VOUT) reads about <b>5 V</b>."
            ),
            (
                "Run check. The M0 line reads 'ok: step, dir, diag, enable, straps, "
                "charge pump, temperature'. M1 and M2 read 'silent' at this stage."
            ),
            (
                "The design also reads IFCNT over UART (step 7). No example does "
                "that yet, so the M0 line of check stands in for it."
            ),
            (
                "Power off. Connect the motor to J8 (A+ A- B+ B-, pin 1 marked). "
                "Power on, 12 V, limit 0.3 A."
            ),
            (
                "Run the jog example with a run current of 0.3 A: set run_current_ma "
                "to 300.0 in jog.rs (the example uses 700), hold_current_ma to half "
                "that. M0 moves back and forth 20 mm, smoothly."
            ),
            (
                "Power off. If the motor buzzes without moving, swap one coil pair "
                "(A+/A- or B+/B-) and retest."
            ),
        ],
        "commands": [
            "cargo run --release --example check",
            "cargo run --release --example jog",
        ],
        "stop": [
            "check reports a FAIL on M0.",
            "Driver or motor hot to touch within a minute.",
            "The motor buzzes without moving after one coil swap.",
        ],
    },
    {
        "title": "Axis M1 (second driver)",
        "tps": "",
        "needs": "Section 7: M0 passes check and moves a motor.",
        "steps": [
            ("R7 R8", "0.11 Ω, 2512 sense resistors, first."),
            (
                "R9 R10 R11 R12 R58",
                ("Small parts. R58 is 1 mm from the ESP32 module: fine tip."),
            ),
            ("C9 C11-C15", "Ceramics, no polarity."),
            ("C10", "1210, 50 V, no polarity."),
            ("C16", "220 µF can: + toward VMOTOR."),
            ("J9", "Motor header, last. Mark pin 1."),
        ],
        "test": [
            (
                "Power off. VMOTOR to GND still high resistance. R8 and R7 read "
                "about <b>0.11 Ω</b>."
            ),
            (
                "12 V, limit 0.3 A, no motor. The driver's 5 V pad (C14, M1_5VOUT) "
                "reads about <b>5 V</b>."
            ),
            "Run check. M0 and M1 read ok. M2 reads 'silent'.",
            "Power off. Connect the motor to J9. Power on, 12 V, limit 0.3 A.",
            (
                "In jog.rs change the axis index from 0 to 1. Run the jog example. "
                "M1 moves smoothly."
            ),
            "Power off.",
        ],
        "commands": [
            "cargo run --release --example check",
            "cargo run --release --example jog",
        ],
        "stop": [
            "check reports a FAIL on M1.",
            "Driver or motor hot to touch within a minute.",
            "The motor buzzes without moving after one coil swap.",
        ],
    },
    {
        "title": "Axis M2 (third driver)",
        "tps": "",
        "needs": "Section 8: M1 passes check and moves a motor.",
        "steps": [
            ("R13 R14", "0.11 Ω, 2512 sense resistors, first."),
            (
                "R15 R16 R17 R18 R59",
                ("Small parts. R59 is 1 mm from the ESP32 module: fine tip."),
            ),
            ("C17 C19-C23", "Ceramics, no polarity."),
            ("C18", "1210, 50 V, no polarity."),
            ("C24", "220 µF can: + toward VMOTOR."),
            ("J10", "Motor header, last. Mark pin 1."),
        ],
        "test": [
            (
                "Power off. VMOTOR to GND still high resistance. R14 and R13 read "
                "about <b>0.11 Ω</b>."
            ),
            (
                "12 V, limit 0.3 A, no motor. The driver's 5 V pad (C22, M2_5VOUT) "
                "reads about <b>5 V</b>."
            ),
            "Run check. M0, M1 and M2 all read ok.",
            "Power off. Connect the motor to J10. Power on, 12 V, limit 0.3 A.",
            (
                "In jog.rs change the axis index to 2. Run the jog example. M2 "
                "moves smoothly."
            ),
            "Power off.",
        ],
        "commands": [
            "cargo run --release --example check",
            "cargo run --release --example jog",
        ],
        "stop": [
            "check reports a FAIL on M2.",
            "Driver or motor hot to touch within a minute.",
            "The motor buzzes without moving after one coil swap.",
        ],
    },
    {
        "title": "Outputs, RGB strip and aux power",
        "tps": "",
        "needs": "Section 3 (rails). Sections 7-9 first: drivers proven before "
        "outputs.",
        "steps": [
            (
                "R21 R22 R23 R24 R25 R53",
                ("Small parts. R53 is 1 mm from the ESP32 module: fine tip."),
            ),
            (
                "Q2 Q3",
                ("AO3400A, SOT-23. Fit them before D2 and D3, which are 0.4 mm away."),
            ),
            ("C27", "1210, RGB reservoir, no polarity."),
            (
                "D2 D3",
                (
                    "SS36. Band (cathode) to the rail: D2 toward 5V_SYS, "
                    "D3 toward VMOTOR."
                ),
            ),
            ("D4", "SS36. Anode on 5V_SYS, band toward the RGB strip (J20)."),
            (
                "D5",
                (
                    "WS2812B-V5 status pixel. Cut corner of the part on the "
                    "cut corner of the silk outline. Heat-sensitive: about "
                    "3 s per pad at 300 &deg;C, and let it cool between pads."
                ),
            ),
            ("J18 J19 J20 J21", "Screw terminals, last."),
        ],
        "test": [
            (
                "12 V on J2, no load on any output. J21 reads VMOTOR, 5V_SYS, 3V3 "
                "and GND on its four pins."
            ),
            (
                "OUT1 off: put a <b>100 Ω</b> resistor across J18 (5 V output). The "
                "load reads <b>0 V</b>."
            ),
            (
                "OUT2 off: put a <b>470 Ω</b> resistor across J19. The load reads "
                "<b>0 V</b>."
            ),
            (
                "OUT1 and OUT2 on: <b>not testable yet</b>. No firmware drives them "
                "(DESIGN_NOTES: wired and waiting). Leave this item open."
            ),
            (
                "Flash any example (USB is enough). D5 fades green in and out "
                "about every 3 s. Dark or another colour: check D5's "
                "orientation and R53."
            ),
            (
                "RGB strip: <b>not testable yet</b>. Leave the strip unplugged until "
                "firmware drives it."
            ),
            "Power off.",
        ],
        "stop": [
            ("The load is not 0 V with an output idle (Q2 or Q3 leaking or shorted)."),
            "D5 hot to touch.",
            "Any screw terminal hot to touch.",
        ],
    },
    {
        "title": "Whole board",
        "tps": "",
        "needs": "Sections 0 to 10.",
        "steps": [],
        "test": [
            (
                "Run check with everything fitted, from the barrel supply. No FAIL "
                "line. A warning is allowed only for an endstop parked on a datum."
            ),
            (
                "Cold-start from the real supply <b>12 times</b>. "
                "F1 must not open. If it nuisance-trips, use the 6.3 A Slo-Blo "
                "045406.3MR in the same holder."
            ),
            ("Run the jog example on M0, M1 and M2 in turn at 0.3 A. Each axis moves."),
        ],
        "stop": ["A section whose test fails. Go back to it before moving on."],
    },
]

PROBE_NOTE = (
    "TP5 and TP6 are both GND. Use TP5 as the "
    "common ground for the scope and the multimeter."
)
