//! The colour of a video (ADR 0020, items 18 and 19): the `.cube` files the
//! user imports, the `Lut` operation and the one 3D table of 65³ points
//! that both the export (`lut3d`) and the preview (WebGL2) apply.
//!
//! Every adjustment is computed here, in Rust, into that table: the export
//! and the preview then do the same trilinear lookup and nothing else, so
//! they cannot drift apart.

use std::path::{Path, PathBuf};

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_store::{Applied, Change, ProjectStore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::reframe::FrameError;

/// Points per side of the table that the export and the preview apply.
pub const GRID_SIZE: usize = 65;

/// Changes when the arithmetic below changes, so the cached tables of an
/// older version are not used.
pub const COLOUR_VERSION: u32 = 1;

/// The gamma of the exposure: BT.1886 on a display.
const GAMMA: f64 = 2.4;

/// BT.709 weights of the luma, on the encoded values.
const LUMA: [f64; 3] = [0.2126, 0.7152, 0.0722];

/// Why a `.cube` file cannot be read: with the line, for the user.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CubeError {
    #[error("line {line}: {message}")]
    Line { line: usize, message: String },
    #[error("{0}")]
    File(String),
}

fn at(line: usize, message: impl Into<String>) -> CubeError {
    CubeError::Line {
        line,
        message: message.into(),
    }
}

/// A 3D table read from a `.cube` file.
#[derive(Debug, Clone, PartialEq)]
pub struct Cube {
    pub title: Option<String>,
    /// Points per side.
    pub size: usize,
    pub domain_min: [f64; 3],
    pub domain_max: [f64; 3],
    /// Red varies fastest: the point (r, g, b) is at `r + g·n + b·n²`.
    pub data: Vec<[f64; 3]>,
}

fn three(line: usize, words: &[&str]) -> Result<[f64; 3], CubeError> {
    if words.len() != 3 {
        return Err(at(line, "three numbers are expected"));
    }
    let mut out = [0.0; 3];
    for (slot, word) in out.iter_mut().zip(words) {
        *slot = word
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .ok_or_else(|| at(line, format!("\"{word}\" is not a number")))?;
    }
    Ok(out)
}

/// Reads a `.cube` file (the Adobe/Resolve format): `TITLE`,
/// `LUT_3D_SIZE` from 2 to 65, `DOMAIN_MIN`, `DOMAIN_MAX`, comments and
/// the points, red fastest. A 1D table, a wrong number of points or an
/// unreadable value is an error with its line.
pub fn parse_cube(text: &str) -> Result<Cube, CubeError> {
    let mut title = None;
    let mut size = None;
    let mut domain_min = [0.0; 3];
    let mut domain_max = [1.0; 3];
    let mut data: Vec<[f64; 3]> = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let content = raw.split('#').next().unwrap_or_default().trim();
        if content.is_empty() {
            continue;
        }
        let words: Vec<&str> = content.split_whitespace().collect();
        match words[0] {
            "TITLE" => {
                let rest = content["TITLE".len()..].trim().trim_matches('"');
                title = Some(rest.to_owned());
            }
            "LUT_3D_SIZE" => {
                let n = words
                    .get(1)
                    .and_then(|word| word.parse::<usize>().ok())
                    .filter(|n| (2..=65).contains(n))
                    .ok_or_else(|| at(line, "LUT_3D_SIZE goes from 2 to 65"))?;
                size = Some(n);
            }
            "LUT_1D_SIZE" => {
                return Err(at(line, "1D tables are not supported: use a 3D LUT"));
            }
            "DOMAIN_MIN" => domain_min = three(line, &words[1..])?,
            "DOMAIN_MAX" => domain_max = three(line, &words[1..])?,
            word if word.starts_with(|c: char| c.is_ascii_alphabetic()) => {
                // Other keywords (LUT_IN_VIDEO_RANGE and the like) change nothing here.
                if !data.is_empty() {
                    return Err(at(line, format!("\"{word}\" among the points")));
                }
            }
            _ => {
                if size.is_none() {
                    return Err(at(line, "the points come before LUT_3D_SIZE"));
                }
                data.push(three(line, &words)?);
            }
        }
    }
    let size = size.ok_or_else(|| CubeError::File("LUT_3D_SIZE is missing".into()))?;
    if data.len() != size * size * size {
        return Err(CubeError::File(format!(
            "{} points for a table of {size}³ = {}",
            data.len(),
            size * size * size
        )));
    }
    if (0..3).any(|c| domain_max[c] <= domain_min[c]) {
        return Err(CubeError::File(
            "DOMAIN_MAX must be above DOMAIN_MIN".into(),
        ));
    }
    Ok(Cube {
        title,
        size,
        domain_min,
        domain_max,
        data,
    })
}

impl Cube {
    /// The table at `rgb`, interpolated between the 8 points around it, as
    /// FFmpeg's `lut3d=interp=trilinear` does.
    pub fn sample(&self, rgb: [f64; 3]) -> [f64; 3] {
        let n = self.size;
        let last = (n - 1) as f64;
        let mut base = [0usize; 3];
        let mut next = [0usize; 3];
        let mut frac = [0.0; 3];
        for c in 0..3 {
            let scale = last / (self.domain_max[c] - self.domain_min[c]);
            let s = ((rgb[c] - self.domain_min[c]) * scale).clamp(0.0, last);
            base[c] = s.floor() as usize;
            next[c] = (base[c] + 1).min(n - 1);
            frac[c] = s - base[c] as f64;
        }
        let point = |r: usize, g: usize, b: usize| self.data[r + g * n + b * n * n];
        let lerp = |a: [f64; 3], b: [f64; 3], t: f64| {
            [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ]
        };
        let (r0, g0, b0) = (base[0], base[1], base[2]);
        let (r1, g1, b1) = (next[0], next[1], next[2]);
        let c00 = lerp(point(r0, g0, b0), point(r1, g0, b0), frac[0]);
        let c10 = lerp(point(r0, g1, b0), point(r1, g1, b0), frac[0]);
        let c01 = lerp(point(r0, g0, b1), point(r1, g0, b1), frac[0]);
        let c11 = lerp(point(r0, g1, b1), point(r1, g1, b1), frac[0]);
        let c0 = lerp(c00, c10, frac[1]);
        let c1 = lerp(c01, c11, frac[1]);
        lerp(c0, c1, frac[2])
    }

    /// The table as a `.cube` file, which FFmpeg's `lut3d` reads.
    pub fn to_text(&self) -> String {
        let mut text = String::with_capacity(self.data.len() * 28 + 64);
        text.push_str(&format!("LUT_3D_SIZE {}\n", self.size));
        for point in &self.data {
            text.push_str(&format!(
                "{:.6} {:.6} {:.6}\n",
                point[0], point[1], point[2]
            ));
        }
        text
    }
}

/// An imported `.cube` file, as the project names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LutRef {
    /// SHA-256 of the file, which is also its name in the LUT folder.
    pub sha256: String,
    /// The `TITLE` of the file, or its name.
    pub title: String,
    pub size: u32,
}

/// The colour of a video: the parameters of its `Lut` operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColourParams {
    pub lut: Option<LutRef>,
    /// How much of the LUT, 0 to 100 %.
    pub intensity: f64,
    /// -2 to +2 EV.
    pub exposure: f64,
    /// -50 to +50.
    pub contrast: f64,
    /// 0 to 200 %.
    pub saturation: f64,
}

impl Default for ColourParams {
    fn default() -> Self {
        Self {
            lut: None,
            intensity: 100.0,
            exposure: 0.0,
            contrast: 0.0,
            saturation: 100.0,
        }
    }
}

impl ColourParams {
    /// Refuses a value out of range: it is never clamped in silence.
    pub fn check(&self) -> Result<(), FrameError> {
        let inside = |value: f64, low: f64, high: f64| (low..=high).contains(&value);
        if !inside(self.intensity, 0.0, 100.0) {
            return Err(FrameError::Invalid(
                "the LUT intensity goes from 0 to 100 %",
            ));
        }
        if !inside(self.exposure, -2.0, 2.0) {
            return Err(FrameError::Invalid("the exposure goes from -2 to +2 EV"));
        }
        if !inside(self.contrast, -50.0, 50.0) {
            return Err(FrameError::Invalid("the contrast goes from -50 to +50"));
        }
        if !inside(self.saturation, 0.0, 200.0) {
            return Err(FrameError::Invalid("the saturation goes from 0 to 200 %"));
        }
        Ok(())
    }

    /// Whether the colour changes nothing: the export then skips it.
    pub fn is_neutral(&self) -> bool {
        (self.lut.is_none() || self.intensity == 0.0)
            && self.exposure == 0.0
            && self.contrast == 0.0
            && self.saturation == 100.0
    }
}

/// The colour of one encoded BT.709 value `rgb`, 0 to 1, in the order of
/// ADR 0020, item 19: exposure, LUT by its intensity, contrast, saturation.
pub fn apply(params: &ColourParams, lut: Option<&Cube>, rgb: [f64; 3]) -> [f64; 3] {
    let gain = 2f64.powf(params.exposure);
    let mut c = rgb.map(|v| {
        (v.max(0.0).powf(GAMMA) * gain)
            .powf(1.0 / GAMMA)
            .clamp(0.0, 1.0)
    });
    if let Some(lut) = lut {
        let t = params.intensity / 100.0;
        let looked = lut.sample(c);
        for i in 0..3 {
            c[i] += (looked[i] - c[i]) * t;
        }
    }
    let k = 1.0 + params.contrast / 100.0;
    c = c.map(|v| ((v - 0.5) * k + 0.5).clamp(0.0, 1.0));
    let s = params.saturation / 100.0;
    let y = LUMA[0] * c[0] + LUMA[1] * c[1] + LUMA[2] * c[2];
    c.map(|v| (y + (v - y) * s).clamp(0.0, 1.0))
}

/// The table of [`GRID_SIZE`]³ points that [`apply`] gives.
pub fn grid(params: &ColourParams, lut: Option<&Cube>) -> Cube {
    let n = GRID_SIZE;
    let step = 1.0 / (n - 1) as f64;
    let mut data = Vec::with_capacity(n * n * n);
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                data.push(apply(
                    params,
                    lut,
                    [r as f64 * step, g as f64 * step, b as f64 * step],
                ));
            }
        }
    }
    Cube {
        title: None,
        size: n,
        domain_min: [0.0; 3],
        domain_max: [1.0; 3],
        data,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> FrameError + '_ {
    move |source| FrameError::Io {
        path: path.display().to_string(),
        source,
    }
}

/// Copies the `.cube` file at `source` into `folder` as `<sha256>.cube`
/// (the original is only read) and returns how the project names it. The
/// file is read first: one that cannot be read is never imported.
pub fn import_lut(source: &Path, folder: &Path) -> Result<LutRef, FrameError> {
    let bytes = std::fs::read(source).map_err(io(source))?;
    let text = String::from_utf8_lossy(&bytes);
    let cube = parse_cube(&text).map_err(|error| FrameError::Cube {
        file: source.display().to_string(),
        error,
    })?;
    let sha256 = hex(&Sha256::digest(&bytes));
    let path = folder.join(format!("{sha256}.cube"));
    if !path.exists() {
        ae_media::write_atomically(&path, |part| std::fs::write(part, &bytes))
            .map_err(io(&path))?;
    }
    let title = cube
        .title
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| {
            source
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
    Ok(LutRef {
        sha256,
        title,
        size: u32::try_from(cube.size).unwrap_or(u32::MAX),
    })
}

/// The LUT the project names, from `folder`. A missing one is an error
/// that gives its title, so the user knows which file to import again.
pub fn load_lut(folder: &Path, lut: &LutRef) -> Result<Cube, FrameError> {
    let path = folder.join(format!("{}.cube", lut.sha256));
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(FrameError::LutMissing(lut.title.clone()))
        }
        Err(error) => return Err(io(&path)(error)),
    };
    if hex(&Sha256::digest(&bytes)) != lut.sha256 {
        return Err(FrameError::LutMissing(lut.title.clone()));
    }
    parse_cube(&String::from_utf8_lossy(&bytes)).map_err(|error| FrameError::Cube {
        file: path.display().to_string(),
        error,
    })
}

/// The table of `params` as a `.cube` file in `cache`, written once and
/// named by its parameters and the LUT it uses.
pub fn grid_file(
    cache: &Path,
    params: &ColourParams,
    lut: Option<&Cube>,
) -> Result<PathBuf, FrameError> {
    let key = serde_json::to_vec(&(COLOUR_VERSION, GRID_SIZE, params))
        .map_err(|error| FrameError::Corrupt(error.to_string()))?;
    let path = cache.join(format!("{}.cube", &hex(&Sha256::digest(&key))[..32]));
    if !path.exists() {
        let text = grid(params, lut).to_text();
        ae_media::write_atomically(&path, |part| std::fs::write(part, text.as_bytes()))
            .map_err(io(&path))?;
    }
    Ok(path)
}

/// The table of `params` for the preview: `GRID_SIZE`³ points of three
/// little-endian 32-bit floats, red fastest, in `cache` next to the
/// `.cube` file of [`grid_file`]. It is read back from that file's text,
/// so the shader of the preview sees the very numbers `lut3d` reads
/// (ADR 0020, item 19).
pub fn grid_binary_file(
    cache: &Path,
    params: &ColourParams,
    lut: Option<&Cube>,
) -> Result<PathBuf, FrameError> {
    let text_file = grid_file(cache, params, lut)?;
    let path = text_file.with_extension("f32");
    if !path.exists() {
        let text = std::fs::read_to_string(&text_file).map_err(io(&text_file))?;
        let cube = parse_cube(&text).map_err(|error| FrameError::Cube {
            file: text_file.display().to_string(),
            error,
        })?;
        let mut bytes = Vec::with_capacity(cube.data.len() * 12);
        for point in &cube.data {
            for value in point {
                bytes.extend_from_slice(&(*value as f32).to_le_bytes());
            }
        }
        ae_media::write_atomically(&path, |part| std::fs::write(part, &bytes))
            .map_err(io(&path))?;
    }
    Ok(path)
}

/// The colour of a video from its operations; `None` without one.
pub fn read_colour(operations: &[Operation]) -> Result<Option<ColourParams>, FrameError> {
    let mut out = None;
    for op in operations
        .iter()
        .filter(|op| op.kind == OpKind::Lut && op.state == OpState::Accepted)
    {
        out = Some(
            serde_json::from_value(op.params.clone())
                .map_err(|error| FrameError::Corrupt(format!("colour {}: {error}", op.id.0)))?,
        );
    }
    Ok(out)
}

/// Sets the colour of the video, or takes it away with `None`. One
/// operation per video, one command, which one undo takes back.
pub fn set_colour(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    params: Option<ColourParams>,
) -> Result<Applied, FrameError> {
    if let Some(params) = &params {
        params.check()?;
    }
    let current = store
        .operations(Some(asset.id))?
        .into_iter()
        .find(|op| op.kind == OpKind::Lut);
    let json = |params: &ColourParams| {
        serde_json::to_value(params).map_err(|error| FrameError::Corrupt(error.to_string()))
    };
    let change = match (current, params) {
        (None, None) => return Err(FrameError::Invalid("the video has no colour to remove")),
        (Some(op), None) => Change::Delete { op },
        (None, Some(params)) => Change::Insert {
            op: Operation {
                id: OpId(0),
                kind: OpKind::Lut,
                anchor: Anchor::Source {
                    asset_id: asset.id,
                    at: Micros::ZERO,
                },
                range: SourceRange::new(Micros::ZERO, asset.probe.duration),
                params: json(&params)?,
                origin: Origin::Manual,
                state: OpState::Accepted,
                pinned: true,
                confidence: None,
                revision: 0,
            },
        },
        (Some(before), Some(params)) => {
            let after = Operation {
                params: json(&params)?,
                state: OpState::Accepted,
                ..before.clone()
            };
            Change::Update { before, after }
        }
    };
    Ok(store.apply("colour.set", vec![change])?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(n: usize) -> String {
        let mut text = String::from("TITLE \"Neutra\"\n# a comment\nLUT_3D_SIZE ");
        text.push_str(&format!("{n}\n"));
        let step = 1.0 / (n - 1) as f64;
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    text.push_str(&format!(
                        "{} {} {}\n",
                        r as f64 * step,
                        g as f64 * step,
                        b as f64 * step
                    ));
                }
            }
        }
        text
    }

    #[test]
    fn a_cube_is_read_and_samples_as_itself() {
        let cube = parse_cube(&identity(5)).unwrap();
        assert_eq!(cube.title.as_deref(), Some("Neutra"));
        assert_eq!(cube.size, 5);
        let out = cube.sample([0.3, 0.61, 0.9]);
        for (a, b) in out.iter().zip([0.3, 0.61, 0.9]) {
            assert!((a - b).abs() < 1e-12);
        }
    }

    #[test]
    fn red_varies_fastest() {
        let mut text = String::from("LUT_3D_SIZE 2\n");
        // Each point says where it is: (r, g, b).
        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    text.push_str(&format!("{r} {g} {b}\n"));
                }
            }
        }
        let cube = parse_cube(&text).unwrap();
        assert_eq!(cube.data[1], [1.0, 0.0, 0.0]);
        assert_eq!(cube.data[2], [0.0, 1.0, 0.0]);
        assert_eq!(cube.data[4], [0.0, 0.0, 1.0]);
    }

    #[test]
    fn errors_give_the_line() {
        let bad = "LUT_3D_SIZE 2\n0 0 0\n1 x 0\n";
        assert_eq!(
            parse_cube(bad),
            Err(CubeError::Line {
                line: 3,
                message: "\"x\" is not a number".into()
            })
        );
        assert!(matches!(
            parse_cube("LUT_1D_SIZE 1024\n"),
            Err(CubeError::Line { line: 1, .. })
        ));
        assert!(matches!(
            parse_cube("LUT_3D_SIZE 66\n"),
            Err(CubeError::Line { line: 1, .. })
        ));
        assert!(matches!(
            parse_cube("LUT_3D_SIZE 2\n0 0 0\n"),
            Err(CubeError::File(_))
        ));
        assert!(matches!(
            parse_cube("0 0 0\n"),
            Err(CubeError::Line { line: 1, .. })
        ));
    }

    #[test]
    fn the_domain_is_honoured() {
        let text = "DOMAIN_MIN 0 0 0\nDOMAIN_MAX 2 2 2\nLUT_3D_SIZE 2\n\
                    0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        let cube = parse_cube(text).unwrap();
        assert_eq!(cube.sample([1.0, 1.0, 1.0]), [0.5, 0.5, 0.5]);
    }

    #[test]
    fn neutral_colour_changes_nothing() {
        let params = ColourParams::default();
        assert!(params.is_neutral());
        for rgb in [[0.0, 0.0, 0.0], [0.2, 0.5, 0.9], [1.0, 1.0, 1.0]] {
            let out = apply(&params, None, rgb);
            for (a, b) in out.iter().zip(rgb) {
                assert!((a - b).abs() < 1e-12, "{out:?} for {rgb:?}");
            }
        }
    }

    #[test]
    fn each_adjustment_does_its_part() {
        let with = |f: fn(&mut ColourParams)| {
            let mut params = ColourParams::default();
            f(&mut params);
            params
        };
        // +1 EV doubles the light: 0.5 encoded becomes 0.5 · 2^(1/2.4).
        let up = apply(&with(|p| p.exposure = 1.0), None, [0.5; 3]);
        assert!((up[0] - 0.5 * 2f64.powf(1.0 / 2.4)).abs() < 1e-12);
        // +50 contrast pushes away from the middle by 1.5.
        let high = apply(&with(|p| p.contrast = 50.0), None, [0.6, 0.5, 0.4]);
        assert!((high[0] - 0.65).abs() < 1e-12 && (high[2] - 0.35).abs() < 1e-12);
        // Saturation 0 leaves the luma alone.
        let grey = apply(&with(|p| p.saturation = 0.0), None, [1.0, 0.0, 0.0]);
        assert!(grey.iter().all(|v| (v - 0.2126).abs() < 1e-12));
        // Out of range is refused.
        assert!(with(|p| p.exposure = 2.5).check().is_err());
        assert!(with(|p| p.saturation = 201.0).check().is_err());
        assert!(with(|p| p.contrast = -51.0).check().is_err());
        assert!(with(|p| p.intensity = 101.0).check().is_err());
    }

    #[test]
    fn the_intensity_mixes_the_lut_in() {
        // A table that inverts.
        let mut text = String::from("LUT_3D_SIZE 2\n");
        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    text.push_str(&format!("{} {} {}\n", 1 - r, 1 - g, 1 - b));
                }
            }
        }
        let cube = parse_cube(&text).unwrap();
        let params = ColourParams {
            intensity: 25.0,
            ..ColourParams::default()
        };
        let out = apply(&params, Some(&cube), [0.2, 0.2, 0.2]);
        // 0.2 + (0.8 - 0.2) · 0.25.
        assert!((out[0] - 0.35).abs() < 1e-12, "{out:?}");
    }

    #[test]
    fn the_grid_samples_back_the_arithmetic() {
        let params = ColourParams {
            exposure: 0.5,
            contrast: 20.0,
            saturation: 140.0,
            ..ColourParams::default()
        };
        let table = grid(&params, None);
        assert_eq!(table.data.len(), 65 * 65 * 65);
        // On a grid point the table is exact; between points, within a little.
        let on = table.sample([0.5, 0.25, 0.75]);
        let exact = apply(&params, None, [0.5, 0.25, 0.75]);
        for (a, b) in on.iter().zip(exact) {
            assert!((a - b).abs() < 1e-12);
        }
        let between = table.sample([0.503, 0.2511, 0.7777]);
        let exact = apply(&params, None, [0.503, 0.2511, 0.7777]);
        for (a, b) in between.iter().zip(exact) {
            assert!((a - b).abs() < 2e-3, "{a} {b}");
        }
        let reread = parse_cube(&table.to_text()).unwrap();
        assert_eq!(reread.size, 65);
    }
}
