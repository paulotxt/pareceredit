//! Face detection on the proxy, for the reframing (ADR 0020, items 1 to 4).
//!
//! The pictures come from FFmpeg as RGB pixels ([`ae_media::VideoFrames`]),
//! never as a file path. The detector runs ten times a second and on the
//! first frame of every scene, on pictures whose longest side is
//! [`ANALYSIS_SIDE`] pixels. Its boxes are kept as fractions of the frame,
//! so they hold for the source at any size.
//!
//! The model is YuNet (`opencv/opencv_zoo`, MIT), run by `tract`. Its
//! download waits for the user's authorisation (blocker B8): until then
//! [`YUNET_SHA256`] is `None`, [`detection_available`] is `false` and no
//! face control is shown (ADR 0020, item 4). The pipeline is tested with a
//! simulated detector; [`YuNet`] is checked against the real model once it
//! exists (task S9-T03, ADR 0020, item 1).

use std::path::Path;
use std::sync::Arc;

use ae_frame::Detection;
use ae_media::{MediaError, VideoFrames};
use ae_tasks::CancelToken;
use thiserror::Error;
use tract_onnx::prelude::*;

/// Version of the face analysis; part of its cache key with the model hash.
pub const FACES_VERSION: u32 = 1;

/// Longest side, in pixels, of the pictures the detector sees.
pub const ANALYSIS_SIDE: u32 = 640;

/// Detections per second, besides the first frame of each scene.
pub const DETECTIONS_PER_SECOND: f64 = 10.0;

/// File name of the model in the models folder.
pub const YUNET_FILE: &str = "face_detection_yunet_2023mar.onnx";

/// SHA-256 of [`YUNET_FILE`]. Written here when the user authorises the
/// download (B8), before it happens; `None` until then.
pub const YUNET_SHA256: Option<&str> = None;

/// Boxes below this confidence are dropped by the detector itself; the
/// tracker drops below 0.6 as well (ADR 0020, item 8).
const MIN_SCORE: f32 = 0.6;

/// At most this many boxes per frame leave the detector.
const MAX_BOXES: usize = 50;

#[derive(Debug, Error)]
pub enum FaceError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error("the face model could not be used: {0}")]
    Model(String),
}

fn model_error(error: impl std::fmt::Display) -> FaceError {
    FaceError::Model(error.to_string())
}

/// Whether the reframing can follow faces: the model hash is known and the
/// model is in `models_dir` (the models manager checked its hash when it
/// downloaded it).
pub fn detection_available(models_dir: &Path) -> bool {
    YUNET_SHA256.is_some() && models_dir.join(YUNET_FILE).is_file()
}

/// One face in one picture, as fractions of the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceBox {
    pub cx: f64,
    pub cy: f64,
    pub w: f64,
    pub h: f64,
    pub score: f32,
}

/// Anything that finds faces in an RGB picture (rows top to bottom, three
/// bytes a pixel).
pub trait FaceDetector {
    fn detect(&mut self, rgb: &[u8], width: u32, height: u32) -> Result<Vec<FaceBox>, FaceError>;
}

/// The size the detector sees: the longest side at most
/// [`ANALYSIS_SIDE`], the proportions kept, both sides even, never larger
/// than the source.
pub fn analysis_size(width: u32, height: u32) -> (u32, u32) {
    let longest = width.max(height).max(1);
    let scale = (f64::from(ANALYSIS_SIDE) / f64::from(longest)).min(1.0);
    let side = |value: u32| {
        let scaled = (f64::from(value) * scale / 2.0).round() as u32 * 2;
        scaled.max(2)
    };
    (side(width), side(height))
}

/// Whether frame `n` is one the detector looks at: the first frame of each
/// tenth of a second, and the first frame of each scene. `scene_starts` is
/// sorted.
pub fn is_detection_frame(n: u32, fps: f64, scene_starts: &[u32]) -> bool {
    let slot = |frame: u32| (f64::from(frame) * DETECTIONS_PER_SECOND / fps + 1e-9).floor();
    n == 0 || slot(n) != slot(n - 1) || scene_starts.binary_search(&n).is_ok()
}

/// Runs `detector` over the frames of `picture` (the proxy) and returns the
/// boxes with their frame numbers.
///
/// `display_size` is the size of the source as it is shown (after the
/// rotation); `scene_starts` are the first frames of the scenes, sorted.
/// `on_progress` receives the number of frames read so far. Returns
/// [`MediaError::Cancelled`] soon after `cancel` is set.
#[allow(clippy::too_many_arguments)]
pub fn detect_faces(
    ffmpeg: &Path,
    picture: &Path,
    display_size: (u32, u32),
    fps: f64,
    scene_starts: &[u32],
    detector: &mut dyn FaceDetector,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(u32),
) -> Result<Vec<Detection>, FaceError> {
    let (width, height) = analysis_size(display_size.0, display_size.1);
    let mut frames = VideoFrames::open(ffmpeg, picture, width, height)?;
    let mut rgb = vec![0u8; frames.frame_bytes()];
    let mut detections = Vec::new();
    let mut n: u32 = 0;
    while frames.read(&mut rgb)? {
        if cancel.is_cancelled() {
            return Err(MediaError::Cancelled.into());
        }
        if is_detection_frame(n, fps, scene_starts) {
            for face in detector.detect(&rgb, width, height)? {
                detections.push(Detection {
                    frame: n,
                    cx: face.cx,
                    cy: face.cy,
                    w: face.w,
                    h: face.h,
                    score: face.score,
                });
            }
        }
        n += 1;
        if n % 30 == 0 {
            on_progress(n);
        }
    }
    frames.finish()?;
    on_progress(n);
    Ok(detections)
}

type Runnable = Arc<TypedRunnableModel>;

/// YuNet run by `tract`, for pictures of one size.
///
/// **Not yet checked against the real model** (B8). The pre- and
/// post-processing follow OpenCV's `FaceDetectorYN`: BGR in 0–255, the
/// picture padded right and bottom to multiples of 32; for each stride of
/// 8, 16 and 32, outputs `cls_*`, `obj_*` and `bbox_*`, the score being
/// `√(cls·obj)` and the box `((col + dx)·s, (row + dy)·s, e^dw·s, e^dh·s)`.
pub struct YuNet {
    model: Runnable,
    /// The outputs of each stride, in the order of [`STRIDES`]: `cls`,
    /// `obj`, `bbox`.
    outputs: Vec<[usize; 3]>,
    width: u32,
    height: u32,
    padded: (u32, u32),
}

const STRIDES: [u32; 3] = [8, 16, 32];

impl YuNet {
    /// Loads the model from `path` for pictures of `width` × `height`.
    pub fn load(path: &Path, width: u32, height: u32) -> Result<Self, FaceError> {
        let padded = (width.div_ceil(32) * 32, height.div_ceil(32) * 32);
        let bytes = std::fs::read(path)
            .map_err(|error| model_error(format!("{}: {error}", path.display())))?;
        let model = tract_onnx::onnx()
            .model_for_read(&mut &bytes[..])
            .and_then(|model| {
                model.with_input_fact(
                    0,
                    f32::fact([1, 3, padded.1 as usize, padded.0 as usize]).into(),
                )
            })
            .and_then(|model| model.into_optimized())
            .and_then(|model| model.into_runnable())
            .map_err(model_error)?;
        let names: Vec<String> = {
            let graph = model.model();
            let outlets = graph.output_outlets().map_err(model_error)?;
            outlets
                .iter()
                .map(|&outlet| {
                    graph
                        .outlet_label(outlet)
                        .map_or_else(|| graph.node(outlet.node).name.clone(), str::to_string)
                })
                .collect()
        };
        let find = |name: String| {
            names.iter().position(|n| *n == name).ok_or_else(|| {
                model_error(format!("output {name} is missing; outputs are {names:?}"))
            })
        };
        let outputs = STRIDES
            .iter()
            .map(|s| {
                Ok([
                    find(format!("cls_{s}"))?,
                    find(format!("obj_{s}"))?,
                    find(format!("bbox_{s}"))?,
                ])
            })
            .collect::<Result<Vec<_>, FaceError>>()?;
        Ok(Self {
            model,
            outputs,
            width,
            height,
            padded,
        })
    }
}

impl FaceDetector for YuNet {
    fn detect(&mut self, rgb: &[u8], width: u32, height: u32) -> Result<Vec<FaceBox>, FaceError> {
        if (width, height) != (self.width, self.height) {
            return Err(model_error(format!(
                "the model was loaded for {}×{}, not {width}×{height}",
                self.width, self.height
            )));
        }
        let input = preprocess(rgb, width, height, self.padded);
        let tensor = Tensor::from_shape(
            &[1, 3, self.padded.1 as usize, self.padded.0 as usize],
            &input,
        )
        .map_err(model_error)?;
        let results = self.model.run(tvec!(tensor.into())).map_err(model_error)?;
        let view = |index: usize| -> Result<Vec<f32>, FaceError> {
            let value = results
                .get(index)
                .ok_or_else(|| model_error("an output is missing"))?;
            Ok(value
                .to_plain_array_view::<f32>()
                .map_err(model_error)?
                .iter()
                .copied()
                .collect())
        };
        let mut levels = Vec::with_capacity(STRIDES.len());
        for indices in &self.outputs {
            levels.push([view(indices[0])?, view(indices[1])?, view(indices[2])?]);
        }
        let raw = decode(&levels, self.padded, MIN_SCORE);
        let (w, h) = (f64::from(width), f64::from(height));
        Ok(raw
            .into_iter()
            .map(|(x, y, bw, bh, score)| FaceBox {
                cx: x / w,
                cy: y / h,
                w: bw / w,
                h: bh / h,
                score,
            })
            .collect())
    }
}

/// RGB rows to the model input: planar BGR in 0–255, padded with zeros to
/// `padded` on the right and at the bottom.
fn preprocess(rgb: &[u8], width: u32, height: u32, padded: (u32, u32)) -> Vec<f32> {
    let (pw, ph) = (padded.0 as usize, padded.1 as usize);
    let (w, h) = (width as usize, height as usize);
    let mut out = vec![0.0f32; 3 * pw * ph];
    for y in 0..h.min(ph) {
        for x in 0..w.min(pw) {
            let pixel = (y * w + x) * 3;
            let Some(&[r, g, b]) = rgb.get(pixel..pixel + 3) else {
                continue;
            };
            let at = y * pw + x;
            out[at] = f32::from(b);
            out[pw * ph + at] = f32::from(g);
            out[2 * pw * ph + at] = f32::from(r);
        }
    }
    out
}

/// The boxes of all strides above `min_score`, in pixels of the padded
/// picture: `(cx, cy, w, h, score)`, the most confident first, at most
/// [`MAX_BOXES`]. `levels` holds `cls`, `obj` and `bbox` for each stride
/// of [`STRIDES`].
fn decode(
    levels: &[[Vec<f32>; 3]],
    padded: (u32, u32),
    min_score: f32,
) -> Vec<(f64, f64, f64, f64, f32)> {
    let mut boxes = Vec::new();
    for (stride, [cls, obj, bbox]) in STRIDES.iter().zip(levels) {
        let cols = (padded.0 / stride) as usize;
        let rows = (padded.1 / stride) as usize;
        let s = f64::from(*stride);
        for index in 0..(rows * cols)
            .min(cls.len())
            .min(obj.len())
            .min(bbox.len() / 4)
        {
            let score = (cls[index].clamp(0.0, 1.0) * obj[index].clamp(0.0, 1.0)).sqrt();
            if score < min_score {
                continue;
            }
            let (row, col) = (index / cols, index % cols);
            let d = &bbox[index * 4..index * 4 + 4];
            boxes.push((
                (col as f64 + f64::from(d[0])) * s,
                (row as f64 + f64::from(d[1])) * s,
                f64::from(d[2]).exp() * s,
                f64::from(d[3]).exp() * s,
                score,
            ));
        }
    }
    boxes.sort_by(|a, b| b.4.total_cmp(&a.4));
    boxes.truncate(MAX_BOXES);
    boxes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analysis_sizes() {
        assert_eq!(analysis_size(1920, 1080), (640, 360));
        assert_eq!(analysis_size(1080, 1920), (360, 640));
        assert_eq!(analysis_size(3840, 2160), (640, 360));
        assert_eq!(analysis_size(320, 240), (320, 240), "never larger");
        assert_eq!(analysis_size(1440, 1080), (640, 480));
    }

    #[test]
    fn ten_a_second_and_every_scene_start() {
        let at_30: Vec<u32> = (0..31)
            .filter(|&n| is_detection_frame(n, 30.0, &[]))
            .collect();
        assert_eq!(at_30, (0..31).step_by(3).collect::<Vec<_>>());
        assert!(is_detection_frame(7, 30.0, &[7, 40]));
        assert!(!is_detection_frame(8, 30.0, &[7, 40]));
        // At 25 frames per second, ten slots a second still.
        assert_eq!(
            (0..25)
                .filter(|&n| is_detection_frame(n, 25.0, &[]))
                .count(),
            10
        );
        // At 29.97, one detection per slot, none skipped.
        assert_eq!(
            (0..2997)
                .filter(|&n| is_detection_frame(n, 30_000.0 / 1001.0, &[]))
                .count(),
            1000
        );
    }

    #[test]
    fn no_model_hash_means_no_detection() {
        // Until B8 is resolved, nothing may offer to follow faces.
        assert!(!detection_available(Path::new(".")));
    }

    #[test]
    fn a_missing_model_is_an_error_that_names_it() {
        let error = YuNet::load(Path::new("missing-yunet.onnx"), 640, 360)
            .err()
            .unwrap();
        assert!(error.to_string().contains("missing-yunet.onnx"), "{error}");
    }

    #[test]
    fn bytes_that_are_not_a_model_are_an_error() {
        let dir = std::env::temp_dir().join("ae-analysis-faces-garbage");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("not a model.onnx");
        std::fs::write(&path, b"not an onnx file").unwrap();
        assert!(matches!(
            YuNet::load(&path, 640, 360),
            Err(FaceError::Model(_))
        ));
    }

    #[test]
    fn preprocess_is_planar_bgr_padded() {
        // 2×1 picture: red, then blue; padded to 32×32.
        let rgb = [255, 0, 0, 0, 0, 255];
        let out = preprocess(&rgb, 2, 1, (32, 32));
        let plane = 32 * 32;
        assert_eq!(out.len(), 3 * plane);
        assert_eq!(
            (out[0], out[plane], out[2 * plane]),
            (0.0, 0.0, 255.0),
            "red pixel as B, G, R"
        );
        assert_eq!(
            (out[1], out[plane + 1], out[2 * plane + 1]),
            (255.0, 0.0, 0.0),
            "blue pixel"
        );
        assert!(out[2..32].iter().all(|&v| v == 0.0), "padding");
    }

    #[test]
    fn decode_places_the_box_of_one_anchor() {
        // A 64×32 padded picture: 8×4 cells at stride 8, 4×2 at 16, 2×1 at 32.
        let padded = (64, 32);
        let level = |stride: u32| {
            let cells = ((64 / stride) * (32 / stride)) as usize;
            [
                vec![0.0f32; cells],
                vec![0.0f32; cells],
                vec![0.0f32; cells * 4],
            ]
        };
        let mut levels = vec![level(8), level(16), level(32)];
        // Stride 16, row 1, column 2: index 1·4 + 2 = 6.
        levels[1][0][6] = 0.9;
        levels[1][1][6] = 0.9;
        levels[1][2][24..28].copy_from_slice(&[0.5, 0.25, 0.0, 1.0f32.ln()]);
        // Below the threshold elsewhere.
        levels[0][0][0] = 0.5;
        levels[0][1][0] = 0.5;
        let boxes = decode(&levels, padded, 0.6);
        assert_eq!(boxes.len(), 1);
        let (cx, cy, w, h, score) = boxes[0];
        assert!(
            (cx - 40.0).abs() < 1e-9 && (cy - 20.0).abs() < 1e-9,
            "{cx} {cy}"
        );
        assert!(
            (w - 16.0).abs() < 1e-6 && (h - 16.0).abs() < 1e-6,
            "{w} {h}"
        );
        assert!((score - 0.9).abs() < 1e-6);
    }
}
