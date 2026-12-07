//! Running a motor until it stalls, judged from the TMC2209's StallGuard reading in StealthChop. Below some speed
//! the reading is low whatever the load and climbs with speed; once the motor runs in its useful range it falls
//! steadily with speed, as the supply runs out of headroom over the back-EMF, and with load. When the rotor lets go
//! the back-EMF vanishes and the reading jumps up, well above the level before, and stays on a new curve at every
//! higher level: a stall is a rise, never a drop. At low speed the jump can be too small to see, so an application
//! that can check position (a homing) should do so after each level too.

/// The time a level cruises, in seconds, when the stroke allows it.
pub const CRUISE_S: f32 = 0.4;
/// The shortest cruise a level is judged on, in seconds: about fifteen samples in its middle.
pub const MIN_CRUISE_S: f32 = 0.12;
/// At or below this, once the motor runs in its useful range, the reading is at its torque limit.
pub const SG_FLOOR: u16 = 2;
/// The mean reading a level needs for the next one to be judged against it.
pub const MIN_BASELINE: f32 = 20.0;
/// Readings above `RISE_FACTOR` times the previous level's mean plus `RISE_MARGIN` mean the rotor let go.
pub const RISE_FACTOR: f32 = 1.5;
pub const RISE_MARGIN: u16 = 30;
/// Readings in a row off the curve that stop a move as stalled.
pub const LET_GO_READINGS: u8 = 3;

/// The stroke, in steps, that ramps from rest up to `speed` at `accel`, cruises `CRUISE_S` and ramps down, within
/// `cap`; none if `cap` cannot hold the ramps and `MIN_CRUISE_S` of cruise.
pub fn cruise_stroke(speed: f32, accel: f32, cap: u32) -> Option<u32> {
    let ramps = speed * speed / accel;
    let stroke = (ramps + speed * CRUISE_S).min(cap as f32);
    (stroke - ramps >= speed * MIN_CRUISE_S).then(|| (stroke as u32).max(1))
}

/// The middle of a `stroke`'s cruise, in milliseconds from the start of the move: where the reading is steady.
pub fn cruise_window_ms(speed: f32, accel: f32, stroke: u32) -> (u64, u64) {
    let ramp = speed / accel;
    let cruise = (stroke as f32 - speed * speed / accel).max(0.0) / speed;
    let at = |share: f32| ((ramp + share * cruise) * 1000.0) as u64;
    (at(0.15), at(0.85))
}

/// The readings of one level's cruise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StallStats {
    pub count: u16,
    pub sum: u32,
    pub min: u16,
    pub max: u16,
}

impl StallStats {
    pub fn record(&mut self, reading: u16) {
        self.min = if self.count == 0 {
            reading
        } else {
            self.min.min(reading)
        };
        self.max = self.max.max(reading);
        self.sum += u32::from(reading);
        self.count = self.count.saturating_add(1);
    }

    pub fn mean(&self) -> f32 {
        if self.count == 0 {
            0.0
        } else {
            self.sum as f32 / f32::from(self.count)
        }
    }

    /// Whether the level read a load worth comparing against, rather than StallGuard's near-zero at low speed.
    pub fn is_baseline(&self) -> bool {
        self.mean() >= MIN_BASELINE
    }
}

/// What a series of levels holds fixed, which decides when its readings can be judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Series {
    /// Each level faster: judged once the reading has started falling with speed.
    RisingSpeed,
    /// Every level at one cruise speed: judged from the first level that reads a baseline.
    OneSpeed,
}

/// Judges a series of levels, each against the one before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StallJudge {
    series: Series,
    previous: Option<StallStats>,
    armed: bool,
}

impl StallJudge {
    pub fn new(series: Series) -> Self {
        Self {
            series,
            previous: None,
            armed: false,
        }
    }

    /// Above this the rotor has let go, once the judge is armed.
    pub fn let_go_above(&self) -> Option<u16> {
        let previous = self.previous.filter(|_| self.armed)?;
        Some((previous.mean() * RISE_FACTOR) as u16 + RISE_MARGIN)
    }

    /// Takes a finished level; true if the rotor let go during it.
    pub fn let_go(&mut self, level: &StallStats) -> bool {
        if level.count < 5 {
            return false;
        }
        if let Some(limit) = self.let_go_above() {
            if level.mean() > f32::from(limit) || level.mean() <= f32::from(SG_FLOOR) / 2.0 {
                return true;
            }
        }
        self.armed |= match (self.series, self.previous) {
            (Series::RisingSpeed, Some(previous)) => {
                previous.is_baseline() && level.mean() < previous.mean()
            }
            (Series::RisingSpeed, None) => false,
            (Series::OneSpeed, _) => level.is_baseline(),
        };
        self.previous = Some(*level);
        false
    }
}

/// Whether one reading mid-move is off the motor's curve, given `let_go_above` from the judge.
pub fn off_curve(reading: u16, let_go_above: Option<u16>) -> bool {
    let_go_above.is_some_and(|limit| reading > limit || reading <= SG_FLOOR)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(readings: &[u16]) -> StallStats {
        let mut stats = StallStats::default();
        for reading in readings {
            stats.record(*reading);
        }
        stats
    }

    /// The index of the first level that let go, each level five readings of its mean.
    fn first_let_go(series: Series, means: &[u16]) -> Option<usize> {
        let mut judge = StallJudge::new(series);
        means
            .iter()
            .position(|mean| judge.let_go(&level(&[*mean; 5])))
    }

    #[test]
    fn a_stroke_holds_the_ramps_and_a_cruise_or_the_level_is_out_of_reach() {
        let stroke = cruise_stroke(1_000.0, 4_000.0, 2_000).unwrap();
        assert_eq!(stroke, 650);
        let (from, to) = cruise_window_ms(1_000.0, 4_000.0, stroke);
        assert!(from >= 250 && from < to && to - from >= 50, "{from} {to}");
        // 300 steps cannot hold two ramps to 1 000 steps/s at 4 000 steps/s² and a cruise.
        assert_eq!(cruise_stroke(1_000.0, 4_000.0, 300), None);
        assert!(cruise_stroke(100.0, 4_000.0, 300).is_some());
    }

    #[test]
    fn stats_keep_the_count_mean_and_range() {
        let stats = level(&[100, 110, 90]);
        assert_eq!((stats.count, stats.min, stats.max), (3, 90, 110));
        assert_eq!(stats.mean(), 100.0);
        assert!(stats.is_baseline());
        assert!(!level(&[4, 6]).is_baseline());
        assert_eq!(StallStats::default().mean(), 0.0);
    }

    #[test]
    fn the_rise_of_a_rotor_that_let_go_fails_and_the_low_speed_climb_does_not() {
        // 32 microsteps from 200 full steps/s by 100: low, climbing, then falling with speed, spinning throughout.
        assert_eq!(
            first_let_go(
                Series::RisingSpeed,
                &[4, 10, 17, 24, 67, 380, 496, 438, 369, 311, 262]
            ),
            None
        );
        // 8 microsteps from 1 000 by 250: falling, then the jump at 2 250 full steps/s when it whined.
        assert_eq!(
            first_let_go(Series::RisingSpeed, &[370, 240, 153, 93, 46, 221, 261, 226]),
            Some(5)
        );
        // Nothing left once in the useful range is the limit too.
        assert_eq!(first_let_go(Series::RisingSpeed, &[300, 250, 1]), Some(2));
        // Near zero from the start is just StallGuard at low speed.
        assert_eq!(first_let_go(Series::RisingSpeed, &[0, 1, 0]), None);
    }

    #[test]
    fn a_one_speed_series_is_judged_from_its_first_baseline_level() {
        // The reading sags a little as the ramps steepen, then jumps when the rotor lets go.
        assert_eq!(first_let_go(Series::OneSpeed, &[120, 118, 112, 108]), None);
        assert_eq!(first_let_go(Series::OneSpeed, &[120, 118, 330]), Some(2));
        assert_eq!(first_let_go(Series::OneSpeed, &[4, 300]), None);
    }

    #[test]
    fn the_judge_arms_its_limit_once_the_reading_falls() {
        let mut judge = StallJudge::new(Series::RisingSpeed);
        assert!(!judge.let_go(&level(&[400; 5])));
        assert_eq!(judge.let_go_above(), None);
        assert!(!off_curve(1_000, judge.let_go_above()));
        assert!(!judge.let_go(&level(&[100; 5])));
        assert_eq!(judge.let_go_above(), Some(180));
        assert!(off_curve(181, judge.let_go_above()));
        assert!(off_curve(SG_FLOOR, judge.let_go_above()));
        assert!(!off_curve(150, judge.let_go_above()));
        // Too few readings to judge leave it as it was.
        assert!(!judge.let_go(&level(&[500, 500])));
        assert_eq!(judge.let_go_above(), Some(180));
    }
}
