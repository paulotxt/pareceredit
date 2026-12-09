//! Exact time arithmetic (docs/adr/0002-modelo-de-tempo.md).
//!
//! Every instant and duration is an integer number of microseconds. Frame
//! rates and time bases are rationals. Nothing here uses floating point,
//! except the explicit conversions meant for display and FFmpeg arguments.

use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

use serde::{Deserialize, Serialize};
use thiserror::Error;

const MICROS_PER_SECOND: i128 = 1_000_000;

/// Errors of the time types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TimeError {
    #[error("rational denominator is zero")]
    ZeroDenominator,
    #[error("frame rate must be greater than zero and at most 1000000 fps")]
    FrameRateOutOfRange,
}

/// An instant or a duration in microseconds, in source or output time.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Micros(pub i64);

impl Micros {
    pub const ZERO: Self = Self(0);

    pub const fn from_millis(millis: i64) -> Self {
        Self(millis * 1_000)
    }

    pub const fn from_secs(secs: i64) -> Self {
        Self(secs * 1_000_000)
    }

    /// Seconds as floating point. Only for display and FFmpeg arguments:
    /// never store the result or convert it back.
    pub fn as_secs_f64(self) -> f64 {
        self.0 as f64 / 1_000_000.0
    }

    pub const fn checked_add(self, other: Self) -> Option<Self> {
        match self.0.checked_add(other.0) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn checked_sub(self, other: Self) -> Option<Self> {
        match self.0.checked_sub(other.0) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }
}

impl Add for Micros {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self(self.0 + other.0)
    }
}

impl Sub for Micros {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self(self.0 - other.0)
    }
}

impl AddAssign for Micros {
    fn add_assign(&mut self, other: Self) {
        self.0 += other.0;
    }
}

impl SubAssign for Micros {
    fn sub_assign(&mut self, other: Self) {
        self.0 -= other.0;
    }
}

impl Neg for Micros {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

/// A rational number, always stored reduced and with a positive denominator,
/// so equal values compare equal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rational {
    num: i64,
    den: i64,
}

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl Rational {
    pub fn new(num: i64, den: i64) -> Result<Self, TimeError> {
        if den == 0 {
            return Err(TimeError::ZeroDenominator);
        }
        // i128 keeps the sign flip of i64::MIN from overflowing.
        let (mut num, mut den) = (i128::from(num), i128::from(den));
        if den < 0 {
            (num, den) = (-num, -den);
        }
        let divisor = gcd(num, den).max(1);
        match (i64::try_from(num / divisor), i64::try_from(den / divisor)) {
            (Ok(num), Ok(den)) => Ok(Self { num, den }),
            // Only reachable for i64::MIN / -1, which has no i64 representation.
            _ => Err(TimeError::ZeroDenominator),
        }
    }

    pub const fn num(self) -> i64 {
        self.num
    }

    pub const fn den(self) -> i64 {
        self.den
    }
}

/// A frame rate: a rational greater than zero and at most 1 000 000 fps.
///
/// The upper bound guarantees that a frame lasts at least one microsecond,
/// which is what makes `floor_to_frame(frame_start(n)) == n` hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "Rational", into = "Rational")]
pub struct FrameRate(Rational);

impl TryFrom<Rational> for FrameRate {
    type Error = TimeError;

    fn try_from(rate: Rational) -> Result<Self, TimeError> {
        let positive = rate.num > 0;
        let at_most_one_per_micro =
            i128::from(rate.num) <= i128::from(rate.den) * MICROS_PER_SECOND;
        if positive && at_most_one_per_micro {
            Ok(Self(rate))
        } else {
            Err(TimeError::FrameRateOutOfRange)
        }
    }
}

impl From<FrameRate> for Rational {
    fn from(rate: FrameRate) -> Self {
        rate.0
    }
}

impl FrameRate {
    pub fn new(num: i64, den: i64) -> Result<Self, TimeError> {
        Self::try_from(Rational::new(num, den)?)
    }

    pub const fn as_rational(self) -> Rational {
        self.0
    }

    /// `time * num` and `den * 1e6`: the frame index is their quotient.
    fn ratio(self, time: Micros) -> (i128, i128) {
        (
            i128::from(time.0) * i128::from(self.0.num),
            i128::from(self.0.den) * MICROS_PER_SECOND,
        )
    }

    /// Index of the frame being shown at `time`.
    pub fn floor_to_frame(self, time: Micros) -> i64 {
        let (numerator, denominator) = self.ratio(time);
        clamp_to_i64(numerator.div_euclid(denominator))
    }

    /// Index of the frame whose start is nearest to `time`; ties go up.
    pub fn round_to_frame(self, time: Micros) -> i64 {
        let (numerator, denominator) = self.ratio(time);
        let quotient = numerator.div_euclid(denominator);
        let remainder = numerator.rem_euclid(denominator);
        clamp_to_i64(if remainder * 2 >= denominator {
            quotient + 1
        } else {
            quotient
        })
    }

    /// First microsecond at or after the exact start of `frame`, or `None`
    /// when it does not fit in [`Micros`].
    ///
    /// Rounding up (not down) is deliberate: at 30000/1001 fps most frames
    /// start between two microseconds, and rounding down would land in the
    /// previous frame.
    pub fn frame_start(self, frame: i64) -> Option<Micros> {
        let numerator =
            (i128::from(frame) * i128::from(self.0.den)).checked_mul(MICROS_PER_SECOND)?;
        let denominator = i128::from(self.0.num);
        let ceil = -(-numerator).div_euclid(denominator);
        i64::try_from(ceil).ok().map(Micros)
    }
}

/// The frame rate upper bound keeps every frame index within the range of the
/// time it came from, so this never clamps in practice; it only avoids a cast.
fn clamp_to_i64(value: i128) -> i64 {
    i64::try_from(value).unwrap_or(if value < 0 { i64::MIN } else { i64::MAX })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn rate(num: i64, den: i64) -> FrameRate {
        FrameRate::new(num, den).unwrap()
    }

    #[test]
    fn rational_is_normalized() {
        let value = Rational::new(60, -2).unwrap();
        assert_eq!((value.num(), value.den()), (-30, 1));
        assert_eq!(Rational::new(0, 5).unwrap(), Rational::new(0, 1).unwrap());
        assert_eq!(Rational::new(1, 0), Err(TimeError::ZeroDenominator));
    }

    #[test]
    fn frame_rate_rejects_invalid_values() {
        assert_eq!(FrameRate::new(0, 1), Err(TimeError::FrameRateOutOfRange));
        assert_eq!(FrameRate::new(-30, 1), Err(TimeError::FrameRateOutOfRange));
        assert_eq!(
            FrameRate::new(1_000_001, 1),
            Err(TimeError::FrameRateOutOfRange)
        );
        assert!(FrameRate::new(1_000_000, 1).is_ok());
    }

    #[test]
    fn ntsc_frames_are_exact() {
        let ntsc = rate(30_000, 1_001);
        // Frame 1 starts at 33366.66... us.
        assert_eq!(ntsc.frame_start(1), Some(Micros(33_367)));
        assert_eq!(ntsc.floor_to_frame(Micros(33_366)), 0);
        assert_eq!(ntsc.floor_to_frame(Micros(33_367)), 1);
        // One hour of NTSC video is 107892 frames, not 108000.
        assert_eq!(ntsc.floor_to_frame(Micros::from_secs(3_600)), 107_892);
    }

    #[test]
    fn rounding_is_explicit() {
        let fps = rate(25, 1);
        assert_eq!(fps.round_to_frame(Micros(19_999)), 0);
        assert_eq!(fps.round_to_frame(Micros(20_000)), 1);
        assert_eq!(fps.floor_to_frame(Micros(39_999)), 0);
        assert_eq!(fps.floor_to_frame(Micros(-1)), -1);
        assert_eq!(fps.round_to_frame(Micros(-20_000)), 0);
    }

    #[test]
    fn frame_start_reports_overflow() {
        assert_eq!(rate(1, 1).frame_start(i64::MAX), None);
    }

    fn any_rate() -> impl Strategy<Value = FrameRate> {
        prop_oneof![
            Just(rate(24_000, 1_001)),
            Just(rate(30_000, 1_001)),
            Just(rate(60_000, 1_001)),
            Just(rate(25, 1)),
            Just(rate(48_000, 1)),
            (1i64..=240_000, 1i64..=1_001).prop_map(|(num, den)| rate(num, den)),
        ]
    }

    proptest! {
        #[test]
        fn frame_start_round_trips(fps in any_rate(), frame in -100_000_000i64..100_000_000) {
            let start = fps.frame_start(frame).unwrap();
            prop_assert_eq!(fps.floor_to_frame(start), frame);
            // The microsecond before belongs to the previous frame.
            prop_assert_eq!(fps.floor_to_frame(start - Micros(1)), frame - 1);
        }

        #[test]
        fn frame_index_is_monotonic(fps in any_rate(), a in any::<i64>(), b in any::<i64>()) {
            let (low, high) = (Micros(a.min(b)), Micros(a.max(b)));
            prop_assert!(fps.floor_to_frame(low) <= fps.floor_to_frame(high));
            prop_assert!(fps.round_to_frame(low) <= fps.round_to_frame(high));
        }

        #[test]
        fn round_is_floor_or_next(fps in any_rate(), time in any::<i64>()) {
            let floor = i128::from(fps.floor_to_frame(Micros(time)));
            let round = i128::from(fps.round_to_frame(Micros(time)));
            prop_assert!(round == floor || round == floor + 1);
        }

        #[test]
        fn rational_ignores_common_factors(
            num in -1_000_000i64..1_000_000,
            den in 1i64..1_000_000,
            factor in 1i64..1_000,
        ) {
            prop_assert_eq!(Rational::new(num, den), Rational::new(num * factor, den * factor));
            prop_assert_eq!(Rational::new(num, den), Rational::new(-num, -den));
        }

    }
}
