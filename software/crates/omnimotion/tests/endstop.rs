use omnimotion::devices::endstop::limit_against;
use omnimotion::{EndstopBank, EndstopConfig, TravelEnd, ENDSTOPS};

const SWITCH: EndstopConfig = EndstopConfig::switch_limit(0, TravelEnd::Max);
const HALL: EndstopConfig = EndstopConfig::hall_limit(0, TravelEnd::Min);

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
    let mut switches = bank(SWITCH);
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
        HALL,
        SWITCH,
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
fn unused_connectors_stay_quiet_and_are_no_limits() {
    let mut unused = bank(EndstopConfig::UNUSED);

    for _ in 0..10 {
        assert_eq!(unused.sample(0x00), 0);
    }
    assert_eq!(unused.triggered_now(0x00), 0);
    assert!(!unused.settling());
    assert_eq!(unused.limits(), 0);
}

/// Normally-closed wiring idles low, so a cut cable reads as triggered.
#[test]
fn inverted_polarity_trips_when_the_input_goes_high() {
    let closed = EndstopConfig {
        active_low: false,
        ..SWITCH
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
    let mut switches = bank(SWITCH);

    switches.sample(low(4));
    switches.sample(low(4));
    assert!(switches.settling());

    switches.reset();
    assert!(!switches.settling());
    assert_eq!(switches.sample(low(4)), 0);
}

/// A job may cross a reference repeatedly, so `sample` still reports it and
/// the limit mask lets the caller decide it is not a fault.
#[test]
fn references_debounce_like_limits_but_are_not_among_them() {
    let mut mixed = EndstopBank::new([
        EndstopConfig::SWITCH_REFERENCE,
        SWITCH,
        EndstopConfig::HALL_REFERENCE,
        EndstopConfig::UNUSED,
        EndstopConfig::UNUSED,
        EndstopConfig::UNUSED,
    ]);
    assert_eq!(mixed.limits(), 0b0000_0010);

    let reference_only = low(0);
    assert_eq!(mixed.sample(reference_only), 0);
    assert_eq!(mixed.sample(reference_only), 0);
    assert_eq!(mixed.sample(reference_only), 1 << 0);
    assert_eq!(mixed.sample(reference_only) & mixed.limits(), 0);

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
    let mut switches = bank(SWITCH);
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

#[test]
fn a_triggered_limit_only_blocks_moves_further_into_it() {
    let mut config = [EndstopConfig::UNUSED; ENDSTOPS];
    config[0] = EndstopConfig::SWITCH_REFERENCE;
    config[3] = EndstopConfig::switch_limit(1, TravelEnd::Min);
    config[4] = EndstopConfig::hall_limit(1, TravelEnd::Max);

    assert_eq!(limit_against(&config, IDLE, &[-1, -1, -1]), None);
    assert_eq!(limit_against(&config, low(3), &[0, -1, 0]), Some(3));
    assert_eq!(limit_against(&config, low(3), &[-1, 1, -1]), None);
    assert_eq!(limit_against(&config, low(4), &[0, 1, 0]), Some(4));
    assert_eq!(limit_against(&config, low(4), &[0, -1, 0]), None);
    // A reference is driven into on purpose.
    assert_eq!(limit_against(&config, low(0), &[-1, -1, -1]), None);
}
