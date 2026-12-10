//! Noise reduction with DeepFilterNet3 (ADR 0015).
//!
//! The inference below is a port of `libDF/src/tract.rs` of DeepFilterNet
//! 0.5.6 (Rikorose/DeepFilterNet, commit 978576a, MIT or Apache-2.0, by
//! Hendrik Schröter) to tract 0.23, for one channel and without the post
//! filter. The upstream crate pins tract 0.19, which has RUSTSEC-2026-0217;
//! the signal processing (STFT, ERB features, masks) still comes from it.
//! The model files are those of `models/DeepFilterNet3_onnx.tar.gz` at the
//! same commit, built into the binary: the denoiser never reads a path and
//! never downloads anything.

use std::collections::VecDeque;

use df::{Complex32, DFState};
use tract_onnx::prelude::*;
use tract_onnx::tract_hir::internal::*;
use tract_onnx::tract_hir::shapefactoid;
use tract_pulse::model::{PulsedModel, PulsedModelExt};

const ENCODER: &[u8] = include_bytes!("../models/deepfilternet3/enc.onnx");
const ERB_DECODER: &[u8] = include_bytes!("../models/deepfilternet3/erb_dec.onnx");
const DF_DECODER: &[u8] = include_bytes!("../models/deepfilternet3/df_dec.onnx");

/// Sample rate the model works at.
pub const SAMPLE_RATE: u32 = 48_000;
/// Samples taken and given back by each call of [`Denoiser::process`].
pub const HOP_SIZE: usize = 480;
const FFT_SIZE: usize = 960;
const FREQS: usize = FFT_SIZE / 2 + 1;
const NB_ERB: usize = 32;
const NB_DF: usize = 96;
const MIN_NB_ERB_FREQS: usize = 2;
const DF_ORDER: usize = 5;
const DF_LOOKAHEAD: usize = 2;
const CONV_LOOKAHEAD: usize = 2;
const CONV_CH: usize = 64;
/// `norm_tau` of the model, in seconds.
const NORM_TAU: f32 = 1.0;
const LOOKAHEAD: usize = if CONV_LOOKAHEAD > DF_LOOKAHEAD {
    CONV_LOOKAHEAD
} else {
    DF_LOOKAHEAD
};
/// Samples the output lags behind the input: the STFT and the lookahead.
pub const DELAY: usize = FFT_SIZE - HOP_SIZE + LOOKAHEAD * HOP_SIZE;

/// Local SNR thresholds of the model (upstream defaults): below the first
/// a frame is noise only; above the second it is clean and left as it is;
/// above the third only the first stage (ERB gains) runs.
const MIN_DB_THRESH: f32 = -10.0;
const MAX_DB_ERB_THRESH: f32 = 30.0;
const MAX_DB_DF_THRESH: f32 = 20.0;

#[derive(Debug, thiserror::Error)]
pub enum DenoiseError {
    #[error("the noise reduction model could not be prepared: {0}")]
    Model(String),
    #[error("the noise reduction model failed on a frame: {0}")]
    Run(String),
}

fn model_error(error: TractError) -> DenoiseError {
    DenoiseError::Model(format!("{error:#}"))
}

fn run_error(error: TractError) -> DenoiseError {
    DenoiseError::Run(format!("{error:#}"))
}

type State = TypedSimpleState;

/// ERB gains and deep filter coefficients of a frame, each when its stage applies.
type Stages = (Option<Vec<f32>>, Option<Vec<f32>>);

/// Streaming noise reduction of one channel at 48 kHz.
pub struct Denoiser {
    enc: State,
    erb_dec: State,
    df_dec: State,
    state: DFState,
    alpha: f32,
    /// Share of the noisy signal mixed back in, from the attenuation limit;
    /// `None` when the attenuation is not limited.
    mix: Option<f32>,
    /// Spectra after the first stage, newest last.
    rolling_y: VecDeque<Vec<Complex32>>,
    /// Noisy spectra, newest last.
    rolling_x: VecDeque<Vec<Complex32>>,
}

impl Denoiser {
    /// Prepares the model. `attenuation_limit_db` bounds how much the noise
    /// is lowered: 0 leaves the signal as it is, 100 or more removes all it can.
    pub fn new(attenuation_limit_db: f32) -> Result<Self, DenoiseError> {
        let limit = attenuation_limit_db.abs();
        let mix = if limit >= 100.0 {
            None
        } else if limit < 0.01 {
            Some(1.0)
        } else {
            Some(10f32.powf(-limit / 20.0))
        };
        let mut state = DFState::new(
            SAMPLE_RATE as usize,
            FFT_SIZE,
            HOP_SIZE,
            NB_ERB,
            MIN_NB_ERB_FREQS,
        );
        state.init_norm_states(NB_DF);
        let zero = vec![Complex32::default(); FREQS];
        Ok(Self {
            enc: spawn(encoder()?)?,
            erb_dec: spawn(erb_decoder()?)?,
            df_dec: spawn(df_decoder()?)?,
            state,
            alpha: norm_alpha(),
            mix,
            rolling_y: std::iter::repeat_n(zero.clone(), DF_ORDER + CONV_LOOKAHEAD).collect(),
            rolling_x: std::iter::repeat_n(zero, DF_ORDER.max(LOOKAHEAD)).collect(),
        })
    }

    /// Takes the next [`HOP_SIZE`] samples of the noisy signal and writes
    /// the enhanced samples [`DELAY`] samples behind them.
    pub fn process(&mut self, noisy: &[f32], enhanced: &mut [f32]) -> Result<(), DenoiseError> {
        debug_assert_eq!(noisy.len(), HOP_SIZE);
        debug_assert_eq!(enhanced.len(), HOP_SIZE);
        // Upstream returns zeros for a silent frame without moving the STFT
        // and the frame buffers on: whatever came just before the silence
        // would then come out after it, and the end of a file, flushed with
        // zeros, would be lost. Every frame goes through the model here.
        let mut spec = vec![Complex32::default(); FREQS];
        self.state.analysis(noisy, &mut spec);
        self.rolling_y.pop_front();
        self.rolling_x.pop_front();
        self.rolling_y.push_back(spec.clone());
        self.rolling_x.push_back(spec.clone());
        if self.mix == Some(1.0) {
            // Unlike upstream, which hands the input back at once, the
            // unprocessed spectrum goes through the same delay, so every
            // limit lines up the same way.
            let mut frame = self.rolling_x[LOOKAHEAD.max(DF_ORDER) - LOOKAHEAD - 1].clone();
            self.state.synthesis(&mut frame, enhanced);
            return Ok(());
        }

        let (gains, coefs) = self.infer(&spec)?;
        if let Some(gains) = gains {
            let frame = &mut self.rolling_y[DF_ORDER - 1];
            self.state.apply_mask(frame, &gains);
        }
        let mut out = self.rolling_y[DF_ORDER - 1].clone();
        if let Some(coefs) = coefs {
            out[..NB_DF].fill(Complex32::default());
            for (k, frame) in self.rolling_x.iter().take(DF_ORDER).enumerate() {
                for f in 0..NB_DF {
                    let at = (f * DF_ORDER + k) * 2;
                    out[f] += frame[f] * Complex32::new(coefs[at], coefs[at + 1]);
                }
            }
        }
        if let Some(mix) = self.mix {
            let noisy_frame = &self.rolling_x[LOOKAHEAD.max(DF_ORDER) - LOOKAHEAD - 1];
            for (value, &noisy) in out.iter_mut().zip(noisy_frame) {
                *value = *value * (1.0 - mix) + noisy * mix;
            }
        }
        self.state.synthesis(&mut out, enhanced);
        Ok(())
    }

    /// Features of the newest spectrum through the three networks: the ERB
    /// gains (if the first stage applies) and the deep filter coefficients
    /// (if the second does), `[NB_DF][DF_ORDER][re, im]`. Which stages apply
    /// depends on the local SNR the encoder estimates.
    fn infer(&mut self, spec: &[Complex32]) -> Result<Stages, DenoiseError> {
        let mut erb = vec![0.0f32; NB_ERB];
        self.state.feat_erb(spec, self.alpha, &mut erb);
        let mut cplx = vec![Complex32::default(); NB_DF];
        self.state.feat_cplx(&spec[..NB_DF], self.alpha, &mut cplx);
        // [1, 2, 1, NB_DF]: the real parts, then the imaginary parts.
        let planar: Vec<f32> = cplx
            .iter()
            .map(|c| c.re)
            .chain(cplx.iter().map(|c| c.im))
            .collect();
        let erb = Tensor::from_shape(&[1, 1, 1, NB_ERB], &erb).map_err(run_error)?;
        let planar = Tensor::from_shape(&[1, 2, 1, NB_DF], &planar).map_err(run_error)?;
        let mut outputs = self
            .enc
            .run(tvec!(erb.into_tvalue(), planar.into_tvalue()))
            .map_err(run_error)?;
        // e0, e1, e2, e3, emb, c0, lsnr
        let lsnr = values(&pop(&mut outputs)?)?
            .first()
            .copied()
            .ok_or_else(|| DenoiseError::Run("the encoder gave no local SNR".into()))?;
        let c0 = pop(&mut outputs)?;
        let emb = pop(&mut outputs)?;

        let gains = if lsnr < MIN_DB_THRESH {
            Some(vec![0.0; NB_ERB])
        } else if lsnr > MAX_DB_ERB_THRESH {
            None
        } else {
            let e3 = pop(&mut outputs)?;
            let e2 = pop(&mut outputs)?;
            let e1 = pop(&mut outputs)?;
            let e0 = pop(&mut outputs)?;
            let mut mask = self
                .erb_dec
                .run(tvec!(emb.clone(), e3, e2, e1, e0))
                .map_err(run_error)?;
            let mask = pop(&mut mask)?;
            Some(values(&mask)?)
        };
        let coefs = if (MIN_DB_THRESH..=MAX_DB_DF_THRESH).contains(&lsnr) {
            let mut coefs = self.df_dec.run(tvec!(emb, c0)).map_err(run_error)?;
            let coefs = pop(&mut coefs)?;
            Some(values(&coefs)?)
        } else {
            None
        };
        Ok((gains, coefs))
    }
}

fn pop(outputs: &mut TVec<TValue>) -> Result<TValue, DenoiseError> {
    outputs
        .pop()
        .ok_or_else(|| DenoiseError::Run("a network gave fewer outputs than expected".into()))
}

fn values(value: &TValue) -> Result<Vec<f32>, DenoiseError> {
    Ok(value
        .to_plain_array_view::<f32>()
        .map_err(run_error)?
        .iter()
        .copied()
        .collect())
}

fn spawn(model: TypedModel) -> Result<State, DenoiseError> {
    let plan = model.into_runnable().map_err(model_error)?;
    SimpleState::new(&plan).map_err(model_error)
}

fn load(bytes: &[u8]) -> Result<InferenceModel, DenoiseError> {
    tract_onnx::onnx()
        .with_ignore_output_shapes(true)
        .model_for_read(&mut &bytes[..])
        .map_err(model_error)
}

/// Sets the input facts with a streaming time axis `S`, then turns the
/// model into one that takes a single frame per call and keeps its state.
fn pulse(
    mut model: InferenceModel,
    inputs: Vec<(&str, InferenceFact)>,
    outputs: &[&str],
    time: &Symbol,
) -> Result<TypedModel, DenoiseError> {
    let names: Vec<&str> = inputs.iter().map(|(name, _)| *name).collect();
    for (index, (_, fact)) in inputs.into_iter().enumerate() {
        model = model.with_input_fact(index, fact).map_err(model_error)?;
    }
    model = model.with_input_names(names).map_err(model_error)?;
    if !outputs.is_empty() {
        model = model.with_outputs_by_name(outputs).map_err(model_error)?;
    }
    model.analyse(true).map_err(model_error)?;
    let mut typed = model.into_typed().map_err(model_error)?;
    typed.declutter().map_err(model_error)?;
    let pulsed = PulsedModel::new(&typed, time.clone(), &1.to_dim()).map_err(model_error)?;
    pulsed
        .into_typed()
        .and_then(|model| model.into_optimized())
        .map_err(model_error)
}

fn fact(shape: ShapeFactoid) -> InferenceFact {
    InferenceFact::dt_shape(f32::datum_type(), shape)
}

fn encoder() -> Result<TypedModel, DenoiseError> {
    let model = load(ENCODER)?;
    let s = model.symbols.sym("S");
    let erb = fact(shapefactoid!(1, 1, s, NB_ERB));
    let spec = fact(shapefactoid!(1, 2, s, NB_DF));
    pulse(
        model,
        vec![("feat_erb", erb), ("feat_spec", spec)],
        &["e0", "e1", "e2", "e3", "emb", "c0", "lsnr"],
        &s,
    )
}

fn erb_decoder() -> Result<TypedModel, DenoiseError> {
    let model = load(ERB_DECODER)?;
    let s = model.symbols.sym("S");
    let hidden = CONV_CH * NB_ERB / 4;
    let (quarter, half) = (NB_ERB / 4, NB_ERB / 2);
    let inputs = vec![
        ("emb", fact(shapefactoid!(1, s, hidden))),
        ("e3", fact(shapefactoid!(1, CONV_CH, s, quarter))),
        ("e2", fact(shapefactoid!(1, CONV_CH, s, quarter))),
        ("e1", fact(shapefactoid!(1, CONV_CH, s, half))),
        ("e0", fact(shapefactoid!(1, CONV_CH, s, NB_ERB))),
    ];
    pulse(model, inputs, &["m"], &s)
}

fn df_decoder() -> Result<TypedModel, DenoiseError> {
    let model = load(DF_DECODER)?;
    let s = model.symbols.sym("S");
    let hidden = CONV_CH * NB_ERB / 4;
    let inputs = vec![
        ("emb", fact(shapefactoid!(1, s, hidden))),
        ("c0", fact(shapefactoid!(1, CONV_CH, s, NB_DF))),
    ];
    pulse(model, inputs, &["coefs"], &s)
}

/// Smoothing of the feature normalisation, as upstream computes it from
/// `norm_tau`: rounded to the fewest decimals that keep it below 1.
fn norm_alpha() -> f32 {
    let dt = HOP_SIZE as f32 / SAMPLE_RATE as f32;
    let alpha = f32::exp(-dt / NORM_TAU);
    let mut rounded = 1.0;
    let mut precision = 3;
    while rounded >= 1.0 {
        let scale = 10i32.pow(precision) as f32;
        rounded = (alpha * scale).round() / scale;
        precision += 1;
    }
    rounded
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The constants above are the model's own configuration.
    #[test]
    fn constants_match_the_model_configuration() {
        let config = include_str!("../models/deepfilternet3/config.ini");
        let value = |section: &str, key: &str| -> String {
            let mut inside = false;
            for line in config.lines() {
                let line = line.trim();
                if line.starts_with('[') {
                    inside = line == format!("[{section}]");
                } else if inside {
                    if let Some((name, value)) = line.split_once('=') {
                        if name.trim() == key {
                            return value.trim().to_owned();
                        }
                    }
                }
            }
            panic!("{section}.{key} missing");
        };
        assert_eq!(value("train", "model"), "deepfilternet3");
        assert_eq!(value("df", "sr"), SAMPLE_RATE.to_string());
        assert_eq!(value("df", "fft_size"), FFT_SIZE.to_string());
        assert_eq!(value("df", "hop_size"), HOP_SIZE.to_string());
        assert_eq!(value("df", "nb_erb"), NB_ERB.to_string());
        assert_eq!(value("df", "nb_df"), NB_DF.to_string());
        assert_eq!(
            value("df", "min_nb_erb_freqs"),
            MIN_NB_ERB_FREQS.to_string()
        );
        assert_eq!(value("df", "df_order"), DF_ORDER.to_string());
        assert_eq!(value("df", "df_lookahead"), DF_LOOKAHEAD.to_string());
        assert_eq!(value("df", "norm_tau"), "1");
        assert_eq!(
            value("deepfilternet", "conv_lookahead"),
            CONV_LOOKAHEAD.to_string()
        );
        assert_eq!(value("deepfilternet", "conv_ch"), CONV_CH.to_string());
    }
}
