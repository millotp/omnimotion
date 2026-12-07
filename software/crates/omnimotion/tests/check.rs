use omnimotion::devices::check::{
    read_endstops, BoardReport, DriverCheck, DriverResult, DriverSamples, EndstopReading,
    Temperature,
};
use omnimotion::devices::inventory::{DriverPresence, Inventory};
use omnimotion::devices::tmc2209::wire::{
    ioin, Pins, IOIN_DIAG as DIAG, IOIN_DIR as DIR, IOIN_ENN as ENN, IOIN_STEP as STEP,
};
use omnimotion::machine::fault::Fault;
use omnimotion::{EndstopConfig, Rails, ENDSTOPS};
use tmc2209::reg;

/// What a correctly wired driver at `address` reports, outputs disabled.
fn wired(address: u8) -> DriverSamples {
    let disabled = Pins {
        disabled: true,
        ..Pins::default()
    };
    let stepped = Pins {
        step: true,
        dir: true,
        ..disabled
    };
    DriverSamples {
        low: reg::IOIN(ioin(address, disabled)),
        high: reg::IOIN(ioin(address, stepped)),
        mcu_diag: [false, false],
        global: reg::GSTAT(0),
        status: reg::DRV_STATUS(0),
    }
}

#[test]
fn a_correctly_wired_driver_passes_at_every_address() {
    for address in 0..3 {
        let check = DriverCheck::judge(address, &wired(address));
        assert!(check.passed(), "address {address}: {check:?}");
    }
}

#[test]
fn each_miswired_line_fails_only_its_own_check() {
    let mut samples = wired(0);
    samples.high = reg::IOIN(samples.high.0 & !STEP);
    let check = DriverCheck::judge(0, &samples);
    assert!(!check.step);
    assert!(check.dir && check.diag && check.straps && check.enable_off);

    let mut samples = wired(1);
    samples.low = reg::IOIN(samples.low.0 | DIR);
    assert!(!DriverCheck::judge(1, &samples).dir);

    let mut samples = wired(0);
    samples.low = reg::IOIN(samples.low.0 & !ENN);
    samples.high = reg::IOIN(samples.high.0 & !ENN);
    assert!(!DriverCheck::judge(0, &samples).enable_off);

    // Strapped as 1 but answering on 2 means the address decode is crossed.
    assert!(!DriverCheck::judge(2, &wired(1)).straps);
}

#[test]
fn diag_must_agree_on_both_sides() {
    let mut samples = wired(0);
    samples.mcu_diag = [true, true];
    assert!(!DriverCheck::judge(0, &samples).diag);

    samples.low = reg::IOIN(samples.low.0 | DIAG);
    samples.high = reg::IOIN(samples.high.0 | DIAG);
    assert!(DriverCheck::judge(0, &samples).diag);
}

#[test]
fn driver_health_flags_fail_the_check() {
    let mut samples = wired(0);
    samples.global = reg::GSTAT(1 << 2);
    assert!(!DriverCheck::judge(0, &samples).charge_pump);

    let mut samples = wired(0);
    samples.status = reg::DRV_STATUS(1 << 0);
    let check = DriverCheck::judge(0, &samples);
    assert_eq!(check.temperature, Temperature::Warning);
    assert!(!check.passed());

    samples.status = reg::DRV_STATUS(0b11);
    assert_eq!(
        DriverCheck::judge(0, &samples).temperature,
        Temperature::Shutdown
    );
}

#[test]
fn endstops_read_against_their_configuration() {
    let mut config = [EndstopConfig::UNUSED; ENDSTOPS];
    config[0] = EndstopConfig::SWITCH;
    config[1] = EndstopConfig::SWITCH;
    config[2] = EndstopConfig {
        active_low: false,
        ..EndstopConfig::SWITCH
    };
    // E0 high (clear), E1 low (triggered), E2 high with NC wiring (triggered),
    // E3 unused and low, E4/E5 unused and high.
    let inputs = 0b11_0101;
    assert_eq!(
        read_endstops(&config, inputs),
        [
            EndstopReading::Clear,
            EndstopReading::Triggered,
            EndstopReading::Triggered,
            EndstopReading::UnexpectedLow,
            EndstopReading::Empty,
            EndstopReading::Empty,
        ]
    );
}

fn report() -> BoardReport {
    BoardReport {
        rails: Rails { motor_mv: 24_000 },
        estop_closed: true,
        oled: None,
        endstop_config: [EndstopConfig::UNUSED; ENDSTOPS],
        endstops: [EndstopReading::Empty; ENDSTOPS],
        drivers: [
            DriverResult::Checked(DriverCheck::judge(0, &wired(0))),
            DriverResult::Checked(DriverCheck::judge(1, &wired(1))),
            DriverResult::Silent,
        ],
    }
}

#[test]
fn a_partly_populated_board_still_passes() {
    let report = report();
    assert!(report.passed());
    assert_eq!(report.warnings(), 0);
}

#[test]
fn faults_and_warnings_are_counted_and_named() {
    let mut report = report();
    report.estop_closed = false;
    report.endstops[3] = EndstopReading::UnexpectedLow;
    report.endstops[0] = EndstopReading::Triggered;
    let mut broken = wired(1);
    broken.high = reg::IOIN(broken.high.0 & !DIR);
    report.drivers[1] = DriverResult::Checked(DriverCheck::judge(1, &broken));
    report.drivers[2] = DriverResult::Mismatched(0x20);

    assert_eq!(report.failures(), 4);
    assert_eq!(report.warnings(), 1);
    let text = report.to_string();
    assert!(text.contains("DIR not seen by driver"), "{text}");
    assert!(text.contains("version 0x20"), "{text}");
    assert!(
        text.ends_with("result: 4 failure(s), 1 warning(s)"),
        "{text}"
    );
}

#[test]
fn supply_and_driver_states_pass_or_fail_the_board() {
    let mut intermittent = report();
    intermittent.drivers[2] = DriverResult::Intermittent;
    assert_eq!(intermittent.failures(), 1);

    // USB power leaves the drivers untested rather than failed.
    let mut report = report();
    report.rails = Rails { motor_mv: 0 };
    report.drivers = [DriverResult::NoMotorSupply; 3];
    assert!(report.passed());
    assert_eq!(report.warnings(), 1);

    report.rails = Rails { motor_mv: 30_000 };
    assert!(!report.passed());
}

#[test]
fn the_inventory_counts_responding_drivers_and_reads_out_whole() {
    let inventory = Inventory {
        oled: Some(0x3C),
        rails: Rails { motor_mv: 24_000 },
        estop_closed: true,
        drivers: [
            DriverPresence::of(Some(0x21)),
            DriverPresence::of(None),
            DriverPresence::of(Some(0x20)),
        ],
    };
    assert_eq!(inventory.responding_axes(), 0b001);
    assert_eq!(inventory.drivers_responding(), 1);
    assert!(inventory.can_run_motors());
    assert!(!Inventory {
        estop_closed: false,
        ..inventory
    }
    .can_run_motors());

    let text = inventory.to_string();
    assert!(text.contains("bulk 24.00 V"), "{text}");
    assert!(text.contains("oled       0x3c responding"), "{text}");
    assert!(
        text.contains("M0 tmc2209, M1 silent, M2 version 0x20"),
        "{text}"
    );
}

#[test]
fn latched_faults_are_named_in_order() {
    let bits = Fault::Supply as u32 | Fault::EStop as u32;
    assert!(Fault::Supply.is_in(bits));
    assert!(!Fault::Diag.is_in(bits));
    assert_eq!(
        Fault::names(bits).collect::<Vec<_>>(),
        ["emergency stop", "motor supply lost"]
    );
    assert_eq!(Fault::all_in(0).next(), None);
}
