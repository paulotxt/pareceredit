//! The One Euro filter (Casiez, Roussel and Vogel, CHI 2012), run in two
//! passes so that it has no delay (ADR 0020, item 9).
//!
//! The filter is a low-pass whose cutoff rises with the speed of the signal:
//! slow movement is smoothed hard (no tremor), fast movement is followed
//! (little lag). One pass still lags; running it again backwards over the
//! result cancels the phase delay. The export knows the whole video, so it
//! may look ahead.

use std::f64::consts::PI;

/// The parameters of the filter. Speeds are in units of the signal per
/// second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OneEuro {
    /// Cutoff, in hertz, when the signal does not move.
    pub min_cutoff: f64,
    /// How much the cutoff rises per unit of speed.
    pub beta: f64,
    /// Cutoff, in hertz, of the speed estimate itself.
    pub d_cutoff: f64,
}

impl OneEuro {
    /// One causal pass over samples taken every `dt` seconds.
    pub fn run(&self, samples: &[f64], dt: f64) -> Vec<f64> {
        let mut out = Vec::with_capacity(samples.len());
        let Some(&first) = samples.first() else {
            return out;
        };
        let mut previous = first;
        let mut speed = 0.0;
        out.push(first);
        for &sample in &samples[1..] {
            let raw_speed = (sample - previous) / dt;
            let a_speed = alpha(self.d_cutoff, dt);
            speed = a_speed * raw_speed + (1.0 - a_speed) * speed;
            let cutoff = self.min_cutoff + self.beta * speed.abs();
            let a = alpha(cutoff, dt);
            previous = a * sample + (1.0 - a) * previous;
            out.push(previous);
        }
        out
    }

    /// A forward pass, then a backward pass over its result: no delay.
    pub fn zero_phase(&self, samples: &[f64], dt: f64) -> Vec<f64> {
        let mut forward = self.run(samples, dt);
        forward.reverse();
        let mut both = self.run(&forward, dt);
        both.reverse();
        both
    }
}

/// The smoothing factor of an exponential filter with this cutoff.
fn alpha(cutoff: f64, dt: f64) -> f64 {
    let tau = 1.0 / (2.0 * PI * cutoff.max(1e-6));
    1.0 / (1.0 + tau / dt)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILTER: OneEuro = OneEuro {
        min_cutoff: 0.5,
        beta: 0.5,
        d_cutoff: 1.0,
    };

    #[test]
    fn a_constant_stays_constant() {
        let out = FILTER.zero_phase(&[3.0; 50], 1.0 / 30.0);
        assert!(out.iter().all(|&x| (x - 3.0).abs() < 1e-12));
    }

    #[test]
    fn empty_and_single_samples() {
        assert!(FILTER.zero_phase(&[], 0.1).is_empty());
        assert_eq!(FILTER.zero_phase(&[2.0], 0.1), vec![2.0]);
    }

    #[test]
    fn one_pass_lags_and_two_passes_do_not() {
        // A ramp: one pass trails behind it, two passes sit on it in the middle.
        let ramp: Vec<f64> = (0..300).map(|i| f64::from(i) / 30.0).collect();
        let one = FILTER.run(&ramp, 1.0 / 30.0);
        let two = FILTER.zero_phase(&ramp, 1.0 / 30.0);
        let lag_one = ramp[150] - one[150];
        let lag_two = (ramp[150] - two[150]).abs();
        assert!(lag_one > 0.05, "one pass lags by {lag_one}");
        assert!(lag_two < lag_one / 10.0, "two passes lag by {lag_two}");
    }

    #[test]
    fn alternating_noise_is_smoothed() {
        let noise: Vec<f64> = (0..300)
            .map(|i| if i % 2 == 0 { 1.0 } else { -1.0 })
            .collect();
        let out = FILTER.zero_phase(&noise, 1.0 / 30.0);
        let worst = out[30..270].iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        assert!(worst < 0.2, "left {worst}");
    }
}
