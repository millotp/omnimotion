use omnimotion::{PowerSource, Rails, SupplyMonitor, Volts};

/// What the ADC pin sees for a given VMOTOR: divided by 11, so 30 V gives
/// 2.727 V.
fn rails(motor: f32) -> Rails {
    Rails::from_pin_mv((motor / 11.0 * 1_000.0) as i32)
}

#[test]
fn the_pin_reading_scales_back_to_the_rail_it_came_from() {
    let rails = rails(24.0);
    assert!(
        (23_950..=24_050).contains(&rails.motor_mv),
        "24 V read back as {} mV",
        rails.motor_mv
    );
    // Negative ADC offset never reports a negative rail.
    assert_eq!(Rails::from_pin_mv(-12).motor_mv, 0);
}

#[test]
fn the_rail_tells_usb_from_a_bulk_supply_in_or_out_of_range() {
    for (volts, source) in [
        // USB alone: the buck is dark and only ADC offset shows on the pin.
        (0.0, PowerSource::UsbOnly),
        (0.3, PowerSource::UsbOnly),
        (12.0, PowerSource::Bulk),
        (19.0, PowerSource::Bulk),
        (24.0, PowerSource::Bulk),
        // A 24 V supply at +5 %, read 5 % high.
        (26.5, PowerSource::Bulk),
        // Present, but the buck cannot make 5 V from it.
        (5.0, PowerSource::BulkOutOfRange),
        // Past what the drivers may run at.
        (30.0, PowerSource::BulkOutOfRange),
    ] {
        assert_eq!(rails(volts).source(), source, "{volts} V");
    }
}

#[test]
fn millivolts_read_out_as_volts_without_losing_the_leading_zero() {
    assert_eq!(Volts(23_991).to_string(), "23.99 V");
    assert_eq!(Volts(5_007).to_string(), "5.00 V");
    assert_eq!(Volts(5_010).to_string(), "5.01 V");
    assert_eq!(Volts(480).to_string(), "0.48 V");
    assert_eq!(Volts(0).to_string(), "0.00 V");
}

#[test]
fn supply_monitor_requires_three_consecutive_bad_readings() {
    let mut monitor = SupplyMonitor::new();

    // One or two transient glitches followed by a good reading do not trip.
    assert!(!monitor.sample(rails(0.0)));
    assert!(!monitor.sample(rails(24.0)));
    assert!(!monitor.sample(rails(9.0)));
    assert!(!monitor.sample(rails(30.0)));
    assert!(!monitor.sample(rails(24.0)));

    // Three bad readings in a row trip the supply fault.
    assert!(!monitor.sample(rails(0.0)));
    assert!(!monitor.sample(rails(0.0)));
    assert!(monitor.sample(rails(0.0)));

    monitor.reset();
    assert!(!monitor.sample(rails(0.0)));
    assert!(!monitor.sample(rails(0.0)));
    assert!(monitor.sample(rails(5.0)));
}
