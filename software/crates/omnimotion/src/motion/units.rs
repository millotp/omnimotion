use crate::motion::planner::{check_rates, Limits, LimitsError};
use crate::AXES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitError {
    InvalidLimits(LimitsError),
    CoordinateOverflow,
    EmptyMove,
}

impl From<LimitsError> for UnitError {
    fn from(error: LimitsError) -> Self {
        Self::InvalidLimits(error)
    }
}

/// Per-axis calibration and limits, in whatever unit the axis uses: millimetres
/// for a linear axis, degrees for a rotary one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisConfig {
    pub steps_per_unit: f32,
    /// Units per second.
    pub max_velocity: f32,
    /// Units per second squared.
    pub max_acceleration: f32,
    /// Units per second the axis may start and stop at without a ramp.
    pub min_velocity: f32,
    /// Where the axis may go once homed. An axis that has one also needs
    /// homing before it takes an absolute target. `None` for an axis that
    /// turns without end.
    pub travel: Option<Travel>,
}

/// The two ends of an axis's travel, in its units from its homed zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Travel {
    pub min: f32,
    pub max: f32,
}

impl AxisConfig {
    pub fn validate(&self) -> Result<(), UnitError> {
        check_rates(
            &[self.steps_per_unit, self.max_acceleration],
            self.min_velocity,
            self.max_velocity,
        )?;
        if let Some(Travel { min, max }) = self.travel {
            if !min.is_finite() || !max.is_finite() {
                return Err(LimitsError::NonFinite.into());
            }
            if min >= max {
                return Err(LimitsError::MinimumExceedsMaximum.into());
            }
        }
        Ok(())
    }

    /// `target`, or where a move to it from `from` must end to stay within
    /// `travel`, in steps. From outside the travel, a move further out goes
    /// nowhere and a move back in is free.
    pub fn limit_target(&self, from: i64, target: i64) -> Result<i64, UnitError> {
        let Some(travel) = self.travel else {
            return Ok(target);
        };
        Ok(if target >= from {
            target.min(self.steps(travel.max)?).max(from)
        } else {
            target.max(self.steps(travel.min)?).min(from)
        })
    }

    pub fn steps(&self, units: f32) -> Result<i64, UnitError> {
        self.validate()?;
        if !units.is_finite() {
            return Err(LimitsError::NonFinite.into());
        }
        let steps = libm::round(units as f64 * self.steps_per_unit as f64);
        const I64_MAX_EXCLUSIVE: f64 = 9_223_372_036_854_775_808.0;
        if !steps.is_finite() || !(-I64_MAX_EXCLUSIVE..I64_MAX_EXCLUSIVE).contains(&steps) {
            return Err(UnitError::CoordinateOverflow);
        }
        Ok(steps as i64)
    }

    pub fn units(&self, steps: i64) -> Result<f32, UnitError> {
        self.validate()?;
        let units = steps as f64 / self.steps_per_unit as f64;
        if units < -f32::MAX as f64 || units > f32::MAX as f64 {
            return Err(UnitError::CoordinateOverflow);
        }
        Ok(units as f32)
    }

    pub fn limits(&self) -> Result<Limits, UnitError> {
        self.validate()?;
        let limits = Limits {
            max_rate: self.max_velocity * self.steps_per_unit,
            min_rate: self.min_velocity * self.steps_per_unit,
            accel: self.max_acceleration * self.steps_per_unit,
        };
        limits.validate()?;
        Ok(limits)
    }
}

pub fn steps_per_mm(
    full_steps_per_rev: u32,
    microsteps: u32,
    mm_per_rev: f32,
) -> Result<f32, UnitError> {
    if !mm_per_rev.is_finite() {
        return Err(LimitsError::NonFinite.into());
    }
    if full_steps_per_rev == 0 || microsteps == 0 || mm_per_rev <= 0.0 {
        return Err(LimitsError::NonPositive.into());
    }
    let product = full_steps_per_rev
        .checked_mul(microsteps)
        .ok_or(UnitError::CoordinateOverflow)?;
    let result = product as f32 / mm_per_rev;
    if !result.is_finite() {
        return Err(UnitError::CoordinateOverflow);
    }
    Ok(result)
}

/// Limits for the master step rate of a coordinated move. Each axis covers
/// `delta[i]` steps while the master covers `max(delta)`, so an axis constrains
/// the master rate by `limit_i * max(delta) / delta[i]`; the tightest wins.
pub fn group_limits(
    configs: &[AxisConfig; AXES],
    delta: &[i64; AXES],
) -> Result<Limits, UnitError> {
    let master = delta.iter().map(|d| d.unsigned_abs()).max().unwrap_or(0);
    if master == 0 {
        return Err(UnitError::EmptyMove);
    }

    let mut limits = Limits {
        max_rate: f32::INFINITY,
        min_rate: f32::INFINITY,
        accel: f32::INFINITY,
    };

    for (config, steps) in configs.iter().zip(delta) {
        let steps = steps.unsigned_abs();
        if steps == 0 {
            continue;
        }
        let scale = master as f32 / steps as f32;
        let axis = config.limits()?;
        limits.max_rate = limits.max_rate.min(axis.max_rate * scale);
        limits.min_rate = limits.min_rate.min(axis.min_rate * scale);
        limits.accel = limits.accel.min(axis.accel * scale);
    }

    limits.validate()?;
    Ok(limits)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RotaryError {
    ZeroPeriod,
    Overflow,
}

/// A rotary period that can always be represented by signed motion counters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RotaryPeriod(i64);

impl RotaryPeriod {
    pub fn new(steps: u64) -> Result<Self, RotaryError> {
        if steps == 0 {
            return Err(RotaryError::ZeroPeriod);
        }
        let steps = i64::try_from(steps).map_err(|_| RotaryError::Overflow)?;
        Ok(Self(steps))
    }

    pub const fn steps(self) -> i64 {
        self.0
    }

    /// Maps an unbounded signed counter into `0..period`.
    pub fn normalize(self, raw: i64) -> i64 {
        raw.rem_euclid(self.0)
    }

    /// Returns the shortest signed delta to an absolute modulo target.
    ///
    /// An exact half turn is resolved in the positive direction.
    pub fn shortest_delta(self, current: i64, target: i64) -> i64 {
        let current = self.normalize(current);
        let target = self.normalize(target);
        let forward = (target - current).rem_euclid(self.0);
        if forward <= self.0 / 2 {
            forward
        } else {
            forward - self.0
        }
    }
}
