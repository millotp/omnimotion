use omnimotion::{EndstopBank, EndstopConfig, EndstopRole, ENDSTOPS};

/// Nothing triggered: every input idles high through its pull-up.
const IDLE: u8 = 0xFF;

fn bank(config: EndstopConfig) -> EndstopBank {
    EndstopBank::new([config; ENDSTOPS])
}

fn low(endstop: usize) -> u8 {
    IDLE & !(1 << endstop)
}

#[test]
fn a_switch_needs_three_agreeing_samples_and_bounce_restarts_the_count() {
    let mut switches = bank(EndstopConfig::SWITCH);
    for _ in 0..10 {
        assert_eq!(switches.sample(IDLE), 0);
    }
    assert!(!switches.settling());

    switches.sample(low(1));
    switches.sample(low(1));
    assert!(switches.settling());
    assert_eq!(switches.sample(IDLE), 0);
    assert!(!switches.settling());

    assert_eq!(switches.sample(low(1)), 0);
    assert_eq!(switches.sample(low(1)), 0);
    assert_eq!(switches.sample(low(1)), 1 << 1);
}

#[test]
fn each_endstop_debounces_on_its_own_type() {
    let mut mixed = EndstopBank::new([
        EndstopConfig::HALL,
        EndstopConfig::SWITCH,
        EndstopConfig::UNUSED,
        EndstopConfig::UNUSED,
        EndstopConfig::UNUSED,
        EndstopConfig::UNUSED,
    ]);

    // Both go low together; only the hall sensor is believed straight away.
    let both = IDLE & !0b11;
    assert_eq!(mixed.sample(both), 1 << 0);
    assert_eq!(mixed.sample(both), 1 << 0);
    assert_eq!(mixed.sample(both), 0b11);
}

#[test]
fn unused_connectors_stay_quiet_and_belong_to_no_role() {
    let mut unused = bank(EndstopConfig::UNUSED);

    for _ in 0..10 {
        assert_eq!(unused.sample(0x00), 0);
    }
    assert_eq!(unused.triggered_now(0x00), 0);
    assert!(!unused.settling());
    assert_eq!(unused.role_mask(EndstopRole::Limit), 0);
    assert_eq!(unused.role_mask(EndstopRole::Reference), 0);
}

/// Normally-closed wiring idles low, so a cut cable reads as triggered.
#[test]
fn inverted_polarity_trips_when_the_input_goes_high() {
    let closed = EndstopConfig {
        active_low: false,
        ..EndstopConfig::SWITCH
    };
    let mut switches = bank(closed);

    assert_eq!(switches.sample(0x00), 0);
    assert_eq!(switches.sample(0x00), 0);
    assert_eq!(switches.sample(0x00), 0);
    assert_eq!(switches.triggered_now(0x00), 0);

    assert_eq!(switches.sample(IDLE), 0);
    assert_eq!(switches.sample(IDLE), 0);
    assert_eq!(switches.sample(IDLE), 0b0011_1111);
}

#[test]
fn reset_clears_a_part_way_debounce() {
    let mut switches = bank(EndstopConfig::SWITCH);

    switches.sample(low(4));
    switches.sample(low(4));
    assert!(switches.settling());

    switches.reset();
    assert!(!switches.settling());
    assert_eq!(switches.sample(low(4)), 0);
}

/// A job may cross a reference repeatedly, so `sample` still reports it and
/// the role mask lets the caller decide it is not a fault.
#[test]
fn references_debounce_like_limits_but_sit_in_their_own_role() {
    let mut mixed = EndstopBank::new([
        EndstopConfig::SWITCH_REFERENCE,
        EndstopConfig::SWITCH,
        EndstopConfig::HALL_REFERENCE,
        EndstopConfig::UNUSED,
        EndstopConfig::UNUSED,
        EndstopConfig::UNUSED,
    ]);
    assert_eq!(mixed.role_mask(EndstopRole::Reference), 0b0000_0101);
    assert_eq!(mixed.role_mask(EndstopRole::Limit), 0b0000_0010);

    let reference_only = low(0);
    assert_eq!(mixed.sample(reference_only), 0);
    assert_eq!(mixed.sample(reference_only), 0);
    assert_eq!(mixed.sample(reference_only), 1 << 0);
    assert_eq!(
        mixed.sample(reference_only) & mixed.role_mask(EndstopRole::Limit),
        0
    );

    // A hall reference trips on its first sample, as a hall limit does.
    assert_eq!(mixed.sample(low(2)) & 1 << 2, 1 << 2);
}

#[test]
fn an_ignored_limit_is_no_fault_until_it_has_released() {
    fn settle(switches: &mut EndstopBank, inputs: u8) -> (u8, u8) {
        switches.sample(inputs);
        switches.sample(inputs);
        let confirmed = switches.sample(inputs);
        (confirmed, switches.faulting(confirmed))
    }
    let mut switches = bank(EndstopConfig::SWITCH);
    assert_eq!(settle(&mut switches, low(4)), (1 << 4, 1 << 4));

    switches.ignore_until_released(1 << 4);
    // Still reported, as homing listens for it; the others still fault.
    assert_eq!(settle(&mut switches, low(4)), (1 << 4, 0));
    assert_eq!(
        settle(&mut switches, low(4) & low(1)),
        (1 << 4 | 1 << 1, 1 << 1)
    );

    assert_eq!(settle(&mut switches, IDLE), (0, 0));
    assert_eq!(settle(&mut switches, low(4)), (1 << 4, 1 << 4));
}
