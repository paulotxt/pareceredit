//! The procedural generators: one per category, each with a few variants
//! drawn from a seed. Own synthesis, so the default library has no licence
//! question (docs/ESPECIFICACAO.md §10).
//!
//! Every sound is at least [`MIN_SECONDS`] long, so its loudness can be
//! measured (one BS.1770 block is 400 ms); short sounds end in silence.

use serde::{Deserialize, Serialize};

use crate::dsp::{fade_edges, samples, sweep, time, Biquad, Pink, Reverb, Rng, Shape, Sine};

/// Shortest sound of the library, in seconds.
pub const MIN_SECONDS: f32 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Whoosh,
    Impact,
    Pop,
    Click,
    Glitch,
    Riser,
    BassHit,
    Transition,
    Cinematic,
    Ambient,
}

impl Category {
    pub const ALL: [Category; 10] = [
        Category::Whoosh,
        Category::Impact,
        Category::Pop,
        Category::Click,
        Category::Glitch,
        Category::Riser,
        Category::BassHit,
        Category::Transition,
        Category::Cinematic,
        Category::Ambient,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Category::Whoosh => "whoosh",
            Category::Impact => "impact",
            Category::Pop => "pop",
            Category::Click => "click",
            Category::Glitch => "glitch",
            Category::Riser => "riser",
            Category::BassHit => "bass_hit",
            Category::Transition => "transition",
            Category::Cinematic => "cinematic",
            Category::Ambient => "ambient",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|category| category.as_str() == text)
    }
}

/// Two channels of the same length at [`crate::dsp::SAMPLE_RATE`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stereo {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

impl Stereo {
    fn silent(seconds: f32) -> Self {
        let length = samples(seconds.max(MIN_SECONDS));
        Self {
            left: vec![0.0; length],
            right: vec![0.0; length],
        }
    }

    pub fn len(&self) -> usize {
        self.left.len()
    }

    pub fn is_empty(&self) -> bool {
        self.left.is_empty()
    }

    /// Adds `value` at `index`, placed by `pan` (−1 left, 1 right) with
    /// constant power.
    fn add(&mut self, index: usize, value: f32, pan: f32) {
        if index >= self.left.len() {
            return;
        }
        let angle = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
        self.left[index] += value * angle.cos();
        self.right[index] += value * angle.sin();
    }

    fn finish(mut self) -> Self {
        let fade = samples(0.003);
        fade_edges(&mut self.left, fade);
        fade_edges(&mut self.right, fade);
        self
    }
}

/// Renders one variant of `category`. The same seed always gives the same
/// samples.
pub fn render(category: Category, seed: u64) -> Stereo {
    let mut rng = Rng::new(seed);
    match category {
        Category::Whoosh => whoosh(&mut rng),
        Category::Impact => impact(&mut rng),
        Category::Pop => pop(&mut rng),
        Category::Click => click(&mut rng),
        Category::Glitch => glitch(&mut rng),
        Category::Riser => riser(&mut rng),
        Category::BassHit => bass_hit(&mut rng),
        Category::Transition => transition(&mut rng),
        Category::Cinematic => cinematic(&mut rng),
        Category::Ambient => ambient(&mut rng),
    }
    .finish()
}

/// Noise through a band pass that sweeps up and back down, moving across
/// the stereo field: air passing by.
fn whoosh(rng: &mut Rng) -> Stereo {
    let seconds = rng.range(0.7, 1.3);
    let mut out = Stereo::silent(seconds);
    let (low, high) = (rng.range(250.0, 450.0), rng.range(2500.0, 4500.0));
    let peak_at = rng.range(0.45, 0.65);
    let direction = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
    let mut noise = Pink::new(rng.next_u64());
    let mut filter = Biquad::new(Shape::BandPass, low, 1.2);
    let length = out.len();
    for index in 0..length {
        let progress = index as f32 / length as f32;
        let towards = if progress < peak_at {
            progress / peak_at
        } else {
            1.0 - (progress - peak_at) / (1.0 - peak_at)
        };
        if index % 32 == 0 {
            filter.set(Shape::BandPass, sweep(low, high, towards), 1.2);
        }
        let envelope = towards.powf(1.6);
        let value = filter.process(noise.sample()) * envelope;
        out.add(index, value, direction * (progress * 2.0 - 1.0) * 0.8);
    }
    out
}

/// A falling low sine (the body) and a short bright noise burst (the
/// transient), in a small room.
fn impact(rng: &mut Rng) -> Stereo {
    let seconds = rng.range(0.9, 1.5);
    let mut out = Stereo::silent(seconds);
    let (start, end) = (rng.range(110.0, 160.0), rng.range(38.0, 50.0));
    let body_decay = rng.range(0.12, 0.22);
    let mut sine = Sine::default();
    let mut noise_rng = Rng::new(rng.next_u64());
    let mut bright = Biquad::new(Shape::HighPass, rng.range(1500.0, 3000.0), 0.7);
    let mut rooms = [Reverb::new(0.72, 0.4, 0), Reverb::new(0.72, 0.4, 23)];
    for index in 0..out.len() {
        let t = time(index);
        let body = sine.next(sweep(start, end, t / 0.08)) * (-t / body_decay).exp();
        let burst = bright.process(noise_rng.white()) * (-t / 0.012).exp() * 0.8;
        let dry = (body * 1.2 + burst).tanh();
        let [left, right] = &mut rooms;
        out.left[index] += dry + left.process(dry) * 0.25;
        out.right[index] += dry + right.process(dry) * 0.25;
    }
    out
}

/// A sine that glides up fast and dies away: a bubble or a cork.
fn pop(rng: &mut Rng) -> Stereo {
    let mut out = Stereo::silent(MIN_SECONDS);
    let (from, to) = (rng.range(250.0, 450.0), rng.range(700.0, 1200.0));
    let glide = rng.range(0.015, 0.03);
    let decay = rng.range(0.035, 0.06);
    let mut sine = Sine::default();
    for index in 0..out.len() {
        let t = time(index);
        let value = sine.next(sweep(from, to, t / glide)) * (-t / decay).exp();
        out.add(index, value, 0.0);
    }
    out
}

/// A few ticks of filtered noise, each with a short resonant body: a
/// switch or a mouse.
fn click(rng: &mut Rng) -> Stereo {
    let mut out = Stereo::silent(MIN_SECONDS);
    let ticks = 2 + (rng.unit() * 2.0) as usize;
    let gap = rng.range(0.008, 0.02);
    let tone = rng.range(1800.0, 3200.0);
    let mut noise = Rng::new(rng.next_u64());
    let mut band = Biquad::new(Shape::BandPass, tone, 4.0);
    let mut sine = Sine::default();
    for index in 0..out.len() {
        let t = time(index);
        let mut value = 0.0;
        for tick in 0..ticks {
            let since = t - tick as f32 * gap;
            if since >= 0.0 {
                let level = if tick == 0 { 1.0 } else { 0.55 };
                value += level * (-since / 0.004).exp() * noise.white();
                value += level * 0.6 * sine.next(tone * 0.5) * (-since / 0.012).exp();
            }
        }
        out.add(index, band.process(value) * 2.0 + value * 0.2, 0.0);
    }
    out
}

/// Chopped, crushed and repeated fragments of tone and noise: a digital
/// fault.
fn glitch(rng: &mut Rng) -> Stereo {
    let seconds = rng.range(0.6, 0.9);
    let mut out = Stereo::silent(seconds);
    let mut index = 0;
    let mut sine = Sine::default();
    let mut noise = Rng::new(rng.next_u64());
    while index < out.len() {
        let length = samples(rng.range(0.015, 0.07));
        let kind = rng.unit();
        let frequency = rng.range(150.0, 2400.0);
        let hold = 1 + (rng.unit() * 24.0) as usize;
        let level = rng.range(0.3, 1.0);
        let pan = rng.range(-0.9, 0.9);
        let silent = rng.unit() < 0.2;
        let mut held = 0.0;
        for step in 0..length {
            if step % hold == 0 {
                held = if kind < 0.5 {
                    sine.next(frequency).signum()
                } else {
                    noise.white()
                };
            }
            let value = if silent { 0.0 } else { held * level * 0.6 };
            out.add(index + step, value, pan);
        }
        index += length;
    }
    out
}

/// Noise and a sine that climb together and grow, then stop: tension before
/// a cut.
fn riser(rng: &mut Rng) -> Stereo {
    let seconds = rng.range(2.0, 3.5);
    let mut out = Stereo::silent(seconds);
    let (from, to) = (rng.range(150.0, 250.0), rng.range(1500.0, 2600.0));
    let mut sine = Sine::default();
    let mut noise = Pink::new(rng.next_u64());
    let mut filter = Biquad::new(Shape::BandPass, from * 4.0, 0.9);
    let length = out.len();
    for index in 0..length {
        let progress = index as f32 / length as f32;
        let frequency = sweep(from, to, progress);
        if index % 32 == 0 {
            filter.set(Shape::BandPass, frequency * 3.0, 0.9);
        }
        let envelope = progress.powf(2.2);
        let value = (sine.next(frequency) * 0.4 + filter.process(noise.sample()) * 1.4) * envelope;
        out.add(index, value, (progress * 6.0).sin() * 0.3);
    }
    out
}

/// A deep sine that drops in pitch and rings out, slightly saturated.
fn bass_hit(rng: &mut Rng) -> Stereo {
    let seconds = rng.range(1.0, 1.6);
    let mut out = Stereo::silent(seconds);
    let (from, to) = (rng.range(90.0, 130.0), rng.range(42.0, 55.0));
    let decay = rng.range(0.3, 0.5);
    let mut sine = Sine::default();
    for index in 0..out.len() {
        let t = time(index);
        let value = (sine.next(sweep(from, to, t / 0.1)) * 1.6).tanh() * (-t / decay).exp();
        out.add(index, value, 0.0);
    }
    out
}

/// A reversed swell of noise into a short whoosh: the sound of a cut.
fn transition(rng: &mut Rng) -> Stereo {
    let seconds = rng.range(1.0, 1.5);
    let mut out = Stereo::silent(seconds);
    let swell_end = rng.range(0.55, 0.7);
    let mut noise = Pink::new(rng.next_u64());
    let mut filter = Biquad::new(Shape::BandPass, 400.0, 0.8);
    let mut rooms = [Reverb::new(0.8, 0.3, 0), Reverb::new(0.8, 0.3, 31)];
    let length = out.len();
    for index in 0..length {
        let progress = index as f32 / length as f32;
        let envelope = if progress < swell_end {
            (progress / swell_end).powf(3.0)
        } else {
            (-(progress - swell_end) * 14.0).exp()
        };
        if index % 32 == 0 {
            filter.set(Shape::BandPass, sweep(300.0, 5000.0, progress), 0.8);
        }
        let dry = filter.process(noise.sample()) * envelope * 1.5;
        let [left, right] = &mut rooms;
        out.left[index] += dry + left.process(dry) * 0.3;
        out.right[index] += dry + right.process(dry) * 0.3;
    }
    out
}

/// A slow boom: low sine and dark noise in a long hall.
fn cinematic(rng: &mut Rng) -> Stereo {
    let seconds = rng.range(2.2, 3.2);
    let mut out = Stereo::silent(seconds);
    let (from, to) = (rng.range(70.0, 90.0), rng.range(30.0, 40.0));
    let mut sine = Sine::default();
    let mut noise = Pink::new(rng.next_u64());
    let mut dark = Biquad::new(Shape::LowPass, rng.range(300.0, 600.0), 0.7);
    let mut halls = [Reverb::new(0.88, 0.5, 0), Reverb::new(0.88, 0.5, 37)];
    for index in 0..out.len() {
        let t = time(index);
        let body = sine.next(sweep(from, to, t / 0.4)) * (-t / 0.5).exp();
        let rumble = dark.process(noise.sample()) * (-t / 0.25).exp() * 2.0;
        let dry = (body + rumble).tanh();
        let [left, right] = &mut halls;
        out.left[index] += dry * 0.8 + left.process(dry) * 0.4;
        out.right[index] += dry * 0.8 + right.process(dry) * 0.4;
    }
    out
}

/// A soft bed: dark noise breathing slowly under two quiet drones.
fn ambient(rng: &mut Rng) -> Stereo {
    let seconds = rng.range(6.0, 8.0);
    let mut out = Stereo::silent(seconds);
    let drones = [rng.range(110.0, 180.0), rng.range(220.0, 330.0)];
    let breath = rng.range(0.15, 0.3);
    let mut sines = [Sine::default(), Sine::default()];
    let mut noises = [Pink::new(rng.next_u64()), Pink::new(rng.next_u64())];
    let mut filters = [
        Biquad::new(Shape::LowPass, 900.0, 0.7),
        Biquad::new(Shape::LowPass, 900.0, 0.7),
    ];
    let length = out.len();
    let fade = samples(1.0) as f32;
    for index in 0..length {
        let t = time(index);
        let edges = (index as f32 / fade)
            .min((length - index) as f32 / fade)
            .min(1.0);
        let swell = 0.75 + 0.25 * (2.0 * std::f32::consts::PI * breath * t).sin();
        let drone = sines[0].next(drones[0]) * 0.12 + sines[1].next(drones[1]) * 0.06;
        let left = filters[0].process(noises[0].sample()) * swell + drone;
        let right = filters[1].process(noises[1].sample()) * swell + drone;
        out.left[index] += left * edges;
        out.right[index] += right * edges;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_category_renders_the_same_sound_for_the_same_seed() {
        for category in Category::ALL {
            let first = render(category, 7);
            assert_eq!(first, render(category, 7), "{category:?}");
            assert_ne!(first, render(category, 8), "{category:?}");
            assert!(first.len() >= samples(MIN_SECONDS), "{category:?}");
            assert!(
                first.left.iter().chain(&first.right).all(|v| v.is_finite()),
                "{category:?}"
            );
        }
    }

    #[test]
    fn categories_round_trip_through_their_names() {
        for category in Category::ALL {
            assert_eq!(Category::parse(category.as_str()), Some(category));
        }
    }
}
