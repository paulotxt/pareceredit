//! Small signal-processing pieces the generators are built from. Everything
//! is deterministic: the same seed gives the same samples on every machine.

use std::f32::consts::PI;

/// Sample rate of every sound in the library and of the effects bus.
pub const SAMPLE_RATE: u32 = 48_000;
const RATE: f32 = SAMPLE_RATE as f32;

/// splitmix64: small, fast and the same everywhere.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `[0, 1)`.
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Uniform in `[low, high)`.
    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }

    /// White noise in `[-1, 1)`.
    pub fn white(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

/// Pink noise (−3 dB per octave), Paul Kellet's economical filter over white
/// noise.
#[derive(Debug, Clone)]
pub struct Pink {
    rng: Rng,
    b: [f32; 3],
}

impl Pink {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
            b: [0.0; 3],
        }
    }

    pub fn sample(&mut self) -> f32 {
        let white = self.rng.white();
        self.b[0] = 0.99765 * self.b[0] + white * 0.099_046;
        self.b[1] = 0.96300 * self.b[1] + white * 0.296_516_4;
        self.b[2] = 0.57000 * self.b[2] + white * 1.052_691_3;
        (self.b[0] + self.b[1] + self.b[2] + white * 0.1848) * 0.2
    }
}

/// A second-order filter (RBJ cookbook), transposed direct form II.
#[derive(Debug, Clone, Default)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    LowPass,
    HighPass,
    /// Band pass with 0 dB at the centre.
    BandPass,
}

impl Biquad {
    pub fn new(shape: Shape, frequency: f32, q: f32) -> Self {
        let mut filter = Self::default();
        filter.set(shape, frequency, q);
        filter
    }

    /// New coefficients, keeping the state: a filter can sweep.
    pub fn set(&mut self, shape: Shape, frequency: f32, q: f32) {
        let frequency = frequency.clamp(10.0, RATE * 0.45);
        let w = 2.0 * PI * frequency / RATE;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q.max(0.05));
        let (b0, b1, b2) = match shape {
            Shape::LowPass => ((1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0),
            Shape::HighPass => ((1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0),
            Shape::BandPass => (alpha, 0.0, -alpha),
        };
        let a0 = 1.0 + alpha;
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = -2.0 * cos / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    pub fn process(&mut self, input: f32) -> f32 {
        let output = self.b0 * input + self.z1;
        self.z1 = self.b1 * input - self.a1 * output + self.z2;
        self.z2 = self.b2 * input - self.a2 * output;
        output
    }
}

/// A sine oscillator whose frequency may change on every sample.
#[derive(Debug, Clone, Default)]
pub struct Sine {
    phase: f32,
}

impl Sine {
    pub fn next(&mut self, frequency: f32) -> f32 {
        let value = (2.0 * PI * self.phase).sin();
        self.phase = (self.phase + frequency / RATE).fract();
        value
    }
}

/// Schroeder reverberator: four parallel combs and two allpasses. The two
/// channels use different delays, which gives the tail some width.
#[derive(Debug, Clone)]
pub struct Reverb {
    combs: Vec<(Vec<f32>, usize, f32)>,
    allpasses: Vec<(Vec<f32>, usize)>,
    damp: f32,
    damped: Vec<f32>,
}

impl Reverb {
    /// `decay` is the feedback of the combs (0 to just under 1); `spread`
    /// lengthens every delay, for the second channel.
    pub fn new(decay: f32, damp: f32, spread: usize) -> Self {
        let combs = [1557, 1617, 1491, 1422]
            .iter()
            .map(|&length| (vec![0.0; length + spread], 0, decay))
            .collect::<Vec<_>>();
        let allpasses = [225, 556]
            .iter()
            .map(|&length| (vec![0.0; length + spread / 2], 0))
            .collect();
        Self {
            damped: vec![0.0; combs.len()],
            combs,
            allpasses,
            damp,
        }
    }

    pub fn process(&mut self, input: f32) -> f32 {
        let mut sum = 0.0;
        for ((buffer, index, feedback), damped) in self.combs.iter_mut().zip(&mut self.damped) {
            let out = buffer[*index];
            *damped = out * (1.0 - self.damp) + *damped * self.damp;
            buffer[*index] = input + *damped * *feedback;
            *index = (*index + 1) % buffer.len();
            sum += out;
        }
        let mut out = sum * 0.25;
        for (buffer, index) in &mut self.allpasses {
            let delayed = buffer[*index];
            let next = out + delayed * 0.5;
            buffer[*index] = next;
            *index = (*index + 1) % buffer.len();
            out = delayed - next * 0.5;
        }
        out
    }
}

/// Seconds to a whole number of samples.
pub fn samples(seconds: f32) -> usize {
    (seconds * RATE).round().max(0.0) as usize
}

/// Time in seconds of sample `index`.
pub fn time(index: usize) -> f32 {
    index as f32 / RATE
}

/// Exponential interpolation between two frequencies: sweeps sound even.
pub fn sweep(from: f32, to: f32, progress: f32) -> f32 {
    from * (to / from).powf(progress.clamp(0.0, 1.0))
}

/// A short raised-cosine fade in and out over `fade` samples, so a sound
/// never starts or ends with a click it did not mean.
pub fn fade_edges(channel: &mut [f32], fade: usize) {
    let fade = fade.min(channel.len() / 2).max(1);
    for index in 0..fade {
        let gain = 0.5 - 0.5 * (PI * index as f32 / fade as f32).cos();
        channel[index] *= gain;
        let last = channel.len() - 1 - index;
        channel[last] *= gain;
    }
}
