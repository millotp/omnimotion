use omnimotion::devices::status::{Rgb, Status, BLINK_MS, BREATH_MS, PEAK, PULSE_MS};

#[test]
fn an_update_outranks_a_running_job() {
    assert_eq!(Status::of(false, false), Status::Alive);
    assert_eq!(Status::of(false, true), Status::Running);
    assert_eq!(Status::of(true, true), Status::Updating);
    assert_eq!(Status::of(true, false), Status::Updating);
}

#[test]
fn alive_fades_green_in_and_out() {
    let at = |ms| Status::Alive.colour(ms);
    assert_eq!(at(0), Rgb::default());
    assert_eq!(
        at(BREATH_MS / 2),
        Rgb {
            r: 0,
            g: PEAK,
            b: 0
        }
    );
    assert_eq!(at(BREATH_MS), Rgb::default());
    assert_eq!(at(BREATH_MS / 4), at(3 * BREATH_MS / 4));
    let rising: Vec<u8> = (0..=BREATH_MS / 2).step_by(50).map(|ms| at(ms).g).collect();
    assert!(rising.windows(2).all(|pair| pair[0] <= pair[1]));
}

#[test]
fn updating_blinks_blue() {
    let at = |ms| Status::Updating.colour(ms);
    assert_eq!(
        at(0),
        Rgb {
            r: 0,
            g: 0,
            b: PEAK
        }
    );
    assert_eq!(at(BLINK_MS / 2), Rgb::default());
    assert_eq!(at(BLINK_MS), at(0));
}

#[test]
fn running_pulses_cyan_twice_a_period() {
    let on: Vec<u64> = (0..PULSE_MS)
        .step_by(50)
        .filter(|&ms| Status::Running.colour(ms) != Rgb::default())
        .collect();
    assert_eq!(on, [0, 50, 200, 250]);
    assert_eq!(
        Status::Running.colour(0),
        Rgb {
            r: 0,
            g: PEAK,
            b: PEAK
        }
    );
}
