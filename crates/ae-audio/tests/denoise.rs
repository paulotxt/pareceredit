//! The DeepFilterNet3 port on synthetic signals (the fixture measurements
//! are in `cargo xtask accept --sprint 5`).

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ae_audio::denoise::{Denoiser, DELAY, HOP_SIZE, SAMPLE_RATE};

/// Deterministic white noise in [-amplitude, amplitude].
fn noise(seconds: usize, amplitude: f32) -> Vec<f32> {
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    (0..seconds * SAMPLE_RATE as usize)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            ((state >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0) * amplitude
        })
        .collect()
}

/// Runs `input` through the denoiser and returns the output aligned with it.
fn run(denoiser: &mut Denoiser, input: &[f32]) -> Vec<f32> {
    let mut padded = input.to_vec();
    padded.resize(input.len() + DELAY + HOP_SIZE, 0.0);
    padded.truncate(padded.len() / HOP_SIZE * HOP_SIZE);
    let mut output = vec![0.0; padded.len()];
    for (noisy, enhanced) in padded
        .chunks_exact(HOP_SIZE)
        .zip(output.chunks_exact_mut(HOP_SIZE))
    {
        denoiser.process(noisy, enhanced).unwrap();
    }
    output[DELAY..DELAY + input.len()].to_vec()
}

fn rms_db(samples: &[f32]) -> f32 {
    let energy = samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32;
    10.0 * energy.max(1e-20).log10()
}

#[test]
fn noise_alone_is_lowered_by_the_attenuation_limit() {
    let input = noise(4, 0.05);
    let output = run(&mut Denoiser::new(20.0).unwrap(), &input);
    // After the first second, when the normalisation has settled.
    let second = SAMPLE_RATE as usize;
    let drop = rms_db(&input[second..]) - rms_db(&output[second..]);
    assert!(drop >= 15.0, "noise lowered by {drop:.1} dB");
    assert!(
        drop <= 21.0,
        "the limit of 20 dB let through a drop of {drop:.1} dB"
    );
}

#[test]
fn no_attenuation_gives_the_input_back() {
    let input = noise(1, 0.1);
    let output = run(&mut Denoiser::new(0.0).unwrap(), &input);
    let worst = input
        .iter()
        .zip(&output)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(worst < 1e-6, "differs by {worst}");
}

#[test]
fn digital_silence_stays_silent() {
    let output = run(
        &mut Denoiser::new(100.0).unwrap(),
        &vec![0.0; SAMPLE_RATE as usize],
    );
    let loudest = output.iter().fold(0.0f32, |max, x| max.max(x.abs()));
    assert!(loudest < 1e-6, "silence came out at {loudest}");
}

/// Sound right before a stretch of digital silence must not come out after
/// it (the upstream shortcut for silent frames did that).
#[test]
fn silence_in_the_middle_keeps_the_timing() {
    let mut input = noise(1, 0.1);
    input.extend(vec![0.0; SAMPLE_RATE as usize / 2]);
    input.extend(noise(1, 0.1));
    let output = run(&mut Denoiser::new(0.0).unwrap(), &input);
    let worst = input
        .iter()
        .zip(&output)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(worst < 1e-5, "differs by {worst}");
}
