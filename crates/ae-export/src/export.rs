//! Export of one source, with or without edits. Edits reach the encoder as
//! a filter graph built from the time map (docs/ESPECIFICACAO.md section 9.7).

use std::path::{Path, PathBuf};

use ae_analysis::measure_loudness;
use ae_audio::chain::{
    finishing_filters, finishing_filters_stereo, normalization_gain, MAX_GAIN_DB,
    MAX_TRUE_PEAK_DBTP, TO_STEREO,
};
use ae_audio::loudness::{integrated_lufs, measure_graph, MEASURE_FILTERS};
use ae_audio::VoiceChain;
use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::ops::{OpId, SourceRange};
use ae_core::time::{FrameRate, Micros, Rational};
use ae_core::timemap::TimeMap;
use ae_frame::{
    final_window, upscale, window_size, Aspect, Centre, FollowMode, Reframe, Size, Zoom, ZoomTrack,
};
use ae_media::{
    encode_frames, encode_h264_mp4, fit_filter, plan_frame, segment_marks, source_colour,
    unmarked_matrix, write_atomically, EncodeSpec, Frame, GraphArgs, H264Encoder, MediaError,
    OverlayInput, PictureInput, TranscodePlan,
};
use ae_subtitles::{Canvas, Engine, Scene};
use ae_tasks::CancelToken;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::cut_graph::{
    build_cut_graph_from, AudioMix, CutGraphError, FrameRange, GraphSources, AUDIO_LABEL,
    VIDEO_LABEL,
};
use crate::presets::{ExportPreset, ExportSettings, MAX_FRAME_RATE};
use crate::validate::{validate_export, ExpectedLoudness, ExpectedOutput};

#[derive(Debug, Error)]
pub enum ExportError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("the destination is the source file itself")]
    WouldOverwriteSource,
    #[error("the exported file failed validation: {0}")]
    Validation(String),
    #[error("the cuts remove everything: there is nothing to export")]
    NothingToExport,
    #[error("the render graph could not be built: {0}")]
    Graph(#[from] CutGraphError),
    #[error("the subtitle font \"{0}\" is not available: import it or choose another template")]
    MissingFont(String),
    #[error("the frame rate must be above 0 and at most {MAX_FRAME_RATE} frames per second")]
    InvalidFrameRate,
    #[error("the video has no subtitles to export")]
    NoCaptions,
}

/// The picture `request` asks for.
fn plan(request: &ExportRequest<'_>) -> Result<TranscodePlan, ExportError> {
    if request.info.video.is_none() {
        return Err(MediaError::NoVideo.into());
    }
    request
        .settings
        .plan(request.info, request.flags)
        .ok_or(ExportError::InvalidFrameRate)
}

/// The edits to apply to the source.
#[derive(Debug, Clone, Copy)]
pub struct Edits<'a> {
    /// What survives the accepted cuts.
    pub cuts: &'a TimeMap,
    /// Stretches of the source to make quieter or louder, with the gain in
    /// hundredths of a dB (breaths turned down, for example).
    pub gains: &'a [(SourceRange, i32)],
    /// Subtitles to burn into the picture, in output time.
    pub subtitles: Option<Subtitles<'a>>,
    /// The sound of an external recorder in place of the camera's, moved
    /// onto the source timeline by [`ae_audio::prepare_voice`] with its
    /// offset and no noise reduction (ADR 0022, item 13). Used as it is
    /// when there is no voice chain; with one, `voice.prepared` already
    /// comes from the recorder and this is not read.
    pub sound: Option<&'a Path>,
    /// The voice chain, when the sound is treated.
    pub voice: Option<Voice<'a>>,
    /// The sound effects, mixed in output time into one stereo file at
    /// 48 kHz (the effects bus of `ae-effects`), added after the shaping of
    /// the voice and before its finishing (docs/ESPECIFICACAO.md §4).
    pub effects: Option<&'a Path>,
    /// Pictures laid over the cut video, from the lowest layer up, under
    /// the subtitles (step 3 of docs/ESPECIFICACAO.md §4, ADR 0019).
    pub overlays: &'a [Overlay<'a>],
    /// The window of each frame: reframing and emphasis zoom (step 2 of
    /// docs/ESPECIFICACAO.md §4, ADR 0020).
    pub framing: Option<Framing<'a>>,
    /// The opener and the closer of a brand kit, around the program.
    pub bumpers: Bumpers<'a>,
}

/// A video played before or after the edited program, scaled to the output
/// (ADR 0022, item 18).
#[derive(Debug, Clone, Copy)]
pub struct Bumper<'a> {
    pub path: &'a Path,
    pub duration: Micros,
    pub has_audio: bool,
}

/// The opener and the closer, when there are any.
#[derive(Debug, Clone, Copy, Default)]
pub struct Bumpers<'a> {
    pub intro: Option<Bumper<'a>>,
    pub outro: Option<Bumper<'a>>,
}

impl Bumpers<'_> {
    pub fn is_empty(&self) -> bool {
        self.intro.is_none() && self.outro.is_none()
    }
}

/// The opener and the closer joined to the program by `concat`.
struct Bumped<'a> {
    inputs: Vec<PictureInput<'a>>,
    filter: String,
    before_frames: i64,
    after_frames: i64,
}

const BUMPED_VIDEO: &str = "bumped_v";
const BUMPED_AUDIO: &str = "bumped_a";

/// The graph that puts `bumpers` around the program at `video` (and
/// `audio`, when the export has sound). Each one is scaled into the output
/// keeping its proportions, with black bars, brought to the output rate
/// and cut or held to a whole number of frames; its sound is resampled to
/// stereo 48 kHz, padded or cut to the same length, or is silence. The
/// program keeps its own loudness: nothing after the join touches it.
fn bumper_graph<'a>(
    bumpers: &Bumpers<'a>,
    first_input: usize,
    (width, height): (u32, u32),
    rate: Rational,
    video: &str,
    audio: Option<&str>,
) -> Option<Bumped<'a>> {
    if bumpers.is_empty() {
        return None;
    }
    let (num, den) = (i128::from(rate.num()), i128::from(rate.den()));
    let frames_of = |duration: Micros| -> i64 {
        let frames = (i128::from(duration.0) * num + den * 500_000) / (den * 1_000_000);
        i64::try_from(frames).unwrap_or(i64::MAX).max(1)
    };
    let mut inputs = Vec::new();
    let mut filter = String::new();
    let mut part = |bumper: &Bumper<'a>, name: &str| -> (i64, String) {
        let index = first_input + inputs.len();
        inputs.push(PictureInput {
            path: bumper.path,
            options: Vec::new(),
        });
        let frames = frames_of(bumper.duration);
        let samples = (i128::from(frames) * i128::from(SAMPLE_RATE) * den + num / 2) / num;
        filter.push_str(&format!(
            ";\n[{index}:v]scale={width}:{height}:force_original_aspect_ratio=decrease,\
             pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,\
             fps={}/{}:start_time=0,format=yuv420p,tpad=stop_mode=clone:stop=1,\
             trim=end_frame={frames},settb={}/{},setpts=N[{name}_v]",
            rate.num(),
            rate.den(),
            rate.den(),
            rate.num()
        ));
        if audio.is_some() {
            let source = if bumper.has_audio {
                format!("[{index}:a]aresample={SAMPLE_RATE},")
            } else {
                format!("anullsrc=r={SAMPLE_RATE}:cl=stereo,")
            };
            filter.push_str(&format!(
                ";\n{source}aformat=sample_fmts=fltp:channel_layouts=stereo,\
                 apad=whole_len={samples},atrim=end_sample={samples},asetpts=N/SR/TB[{name}_a]"
            ));
        }
        (frames, name.to_owned())
    };
    let intro = bumpers.intro.as_ref().map(|bumper| part(bumper, "intro"));
    let outro = bumpers.outro.as_ref().map(|bumper| part(bumper, "outro"));
    filter.push_str(&format!(";\n[{video}]setsar=1[program_v]"));
    if let Some(audio) = audio {
        filter.push_str(&format!(
            ";\n[{audio}]aresample={SAMPLE_RATE},aformat=sample_fmts=fltp:channel_layouts=stereo[program_a]"
        ));
    }
    let names: Vec<&str> = intro
        .iter()
        .map(|(_, name)| name.as_str())
        .chain(std::iter::once("program"))
        .chain(outro.iter().map(|(_, name)| name.as_str()))
        .collect();
    let joined: String = names
        .iter()
        .map(|name| match audio {
            Some(_) => format!("[{name}_v][{name}_a]"),
            None => format!("[{name}_v]"),
        })
        .collect();
    let outputs = match audio {
        Some(_) => format!("[{BUMPED_VIDEO}][{BUMPED_AUDIO}]"),
        None => format!("[{BUMPED_VIDEO}]"),
    };
    filter.push_str(&format!(
        ";\n{joined}concat=n={}:v=1:a={}{outputs}\n",
        names.len(),
        usize::from(audio.is_some())
    ));
    Some(Bumped {
        inputs,
        filter,
        before_frames: intro.map_or(0, |(frames, _)| frames),
        after_frames: outro.map_or(0, |(frames, _)| frames),
    })
}

/// The window of each frame of a video: its format and its zooms.
#[derive(Clone, Copy)]
pub struct Framing<'a> {
    /// The format and the holds; `None` keeps the proportions of the source.
    pub reframe: Option<&'a Reframe>,
    /// The accepted zooms, in source time. The ones whose word is cut
    /// leave the output here.
    pub zooms: &'a [Zoom],
    /// The centre of the reframing window outside the holds at a moment of
    /// the source, in pixels of the frame as shown: the middle, or the face.
    pub follow: &'a dyn Fn(Micros) -> Centre,
    /// The colour of the video as one table of 65³ points in a `.cube`
    /// file (`ae_frame::colour::grid_file`), after the window.
    pub colour: Option<&'a Path>,
}

impl std::fmt::Debug for Framing<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Framing")
            .field("reframe", &self.reframe)
            .field("zooms", &self.zooms)
            .field("colour", &self.colour)
            .finish_non_exhaustive()
    }
}

/// A zoom that enlarges the picture past the resolution available (ADR
/// 0020, item 15).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZoomWarning {
    /// The zooms, more than one when close ones merged.
    pub ids: Vec<OpId>,
    /// Where the peak starts, in output time.
    pub at: Micros,
    /// How much the picture is enlarged at the peak.
    pub factor: f64,
}

/// How much the export enlarges the picture, when it does. No warning
/// stops the export: the choice is the user's.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UpscaleReport {
    /// The reframing window has fewer pixels than the output, by this factor.
    pub format: Option<f64>,
    pub zooms: Vec<ZoomWarning>,
}

impl UpscaleReport {
    pub fn is_empty(&self) -> bool {
        self.format.is_none() && self.zooms.is_empty()
    }
}

/// What the export does for the window of each frame.
struct Reframing {
    /// Keeps the picture at the size shown (the scale of each frame comes
    /// after); `width` and `height` are those of the output.
    plan: TranscodePlan,
    reframe: Option<Reframe>,
    zooms: ZoomTrack,
    source: Size,
    output: (u32, u32),
    upscale: UpscaleReport,
    /// The colour filters, after the crop; empty without colour.
    colour: String,
}

/// Names of the scale and the crop that [`crop_filter`] drives.
const SCALE_NAME: &str = "scale@frame";
const CROP_NAME: &str = "crop@frame";

/// What the export makes of the frame of a video: the framing it applies
/// (the Vertical preset forces 9:16 and gives a format to a video without
/// one, ADR 0020, item 10), the window, the output size, the zooms left in
/// the output and the warnings. The preview asks the same function, so
/// the two never disagree on the window (ADR 0020, item 14).
#[derive(Debug, Clone)]
pub struct FramePlan {
    pub reframe: Option<Reframe>,
    pub zooms: ZoomTrack,
    /// The frame as shown, upright.
    pub source: Size,
    /// The reframing window; the whole frame without a format.
    pub window: Size,
    pub output: (u32, u32),
    pub upscale: UpscaleReport,
}

/// The [`FramePlan`] of a video exported with `settings`. Fails like the
/// export would: no picture, or a frame rate out of range.
pub fn frame_plan(
    settings: &ExportSettings,
    info: &MediaInfo,
    flags: &MediaFlags,
    reframe: Option<&Reframe>,
    zooms: &[Zoom],
    cuts: &TimeMap,
) -> Result<FramePlan, ExportError> {
    let video = info.video.as_ref().ok_or(MediaError::NoVideo)?;
    let plain = settings
        .plan(info, flags)
        .ok_or(ExportError::InvalidFrameRate)?;
    let (width, height) = video.display_size();
    let source = Size::new(width, height);
    let mut reframe = reframe.cloned();
    if settings.preset == ExportPreset::Vertical {
        let reframe = reframe.get_or_insert(Reframe {
            aspect: Aspect::Vertical,
            mode: FollowMode::Center,
            holds: Vec::new(),
        });
        reframe.aspect = Aspect::Vertical;
    }
    let (window, output) = match &reframe {
        Some(reframe) => {
            let window = window_size(source, reframe.aspect);
            let output = settings
                .preset
                .reframed_size(reframe.aspect, (window.width, window.height));
            (window, output)
        }
        // The size of the plain export: never enlarged.
        None => (source, (plain.width, plain.height)),
    };
    let zooms = ZoomTrack::new(zooms, |at| cuts.to_output(at).is_some());
    let upscale = UpscaleReport {
        format: upscale(window.width, output.0, 1.0).format,
        zooms: zooms
            .spans
            .iter()
            .filter_map(|span| {
                let factor = upscale(window.width, output.0, span.scale).zoom?;
                Some(ZoomWarning {
                    ids: span.ids.clone(),
                    at: cuts.to_output_clamped(span.peak_start),
                    factor,
                })
            })
            .collect(),
    };
    Ok(FramePlan {
        reframe,
        zooms,
        source,
        window,
        output,
        upscale,
    })
}

fn reframing(
    request: &ExportRequest<'_>,
    framing: &Framing<'_>,
    cuts: &TimeMap,
) -> Result<Reframing, ExportError> {
    // The checks of the plain plan: a picture, a frame rate in range.
    plan(request)?;
    let video = request.info.video.as_ref().ok_or(MediaError::NoVideo)?;
    let FramePlan {
        reframe,
        zooms,
        source,
        output,
        upscale,
        ..
    } = frame_plan(
        &request.settings,
        request.info,
        request.flags,
        framing.reframe,
        framing.zooms,
        cuts,
    )?;
    let mut plan = plan_frame(
        request.info,
        request.flags,
        Frame::Stretch {
            width: source.width,
            height: source.height,
        },
        request.settings.frame_rate,
    )
    .ok_or(ExportError::InvalidFrameRate)?;
    plan.width = output.0;
    plan.height = output.1;
    let colour = match framing.colour {
        Some(grid) => colour_filter(grid, video, request.flags.hdr.is_some()),
        None => String::new(),
    };
    Ok(Reframing {
        plan,
        reframe,
        zooms,
        source,
        output,
        upscale,
        colour,
    })
}

/// `path` as an option value inside a filtergraph: forward slashes, quoted,
/// with the colon of the drive and any quote escaped.
pub fn filter_path(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    // Two levels read it: the graph takes the quotes away and keeps what is
    // inside as it is; the options then read `\:` as a colon and `\'` as
    // a quote. A quote in the path closes the quoting, gives `\'` and opens
    // it again.
    let escaped = text.replace(':', "\\:").replace('\'', "'\\\\\\''");
    format!("'{escaped}'")
}

/// The colour table applied in RGB (ADR 0020, item 19): the conversion to
/// RGB and back is explicit, with the matrix and the range of the source
/// (BT.709 and limited when it does not say; BT.709 and limited after the
/// tone mapping of an HDR source). The table is applied in 32-bit float
/// with the trilinear interpolation the preview repeats.
fn colour_filter(grid: &Path, video: &ae_core::media::VideoStream, hdr: bool) -> String {
    let (matrix, range) = source_colour(video, hdr);
    format!(
        "scale=in_color_matrix={matrix}:in_range={range}:flags=accurate_rnd+full_chroma_int+full_chroma_inp,format=gbrpf32le,\
         lut3d=file={}:interp=trilinear,\
         scale=out_color_matrix={matrix}:out_range={range}:flags=accurate_rnd+full_chroma_int,format=yuv420p",
        filter_path(grid)
    )
}

/// The scale and the crop of each frame of the source at `rate` that
/// `keep` keeps: the whole picture is scaled so that the final window of
/// the frame ([`final_window`]) has the output size, then the window is
/// cut out. A still window is one scale and one crop; a moving one is
/// driven by `sendcmd`, with a command at each frame where it changes,
/// half a frame early so that rounding never puts it on the wrong frame.
/// The crop moves in steps of one output pixel.
fn crop_filter(
    reframing: &Reframing,
    follow: &dyn Fn(Micros) -> Centre,
    keep: &[FrameRange],
    rate: FrameRate,
) -> String {
    let fps = rate.as_rational();
    let (num, den) = (i128::from(fps.num()), i128::from(fps.den()));
    let (sw, sh) = (
        f64::from(reframing.source.width),
        f64::from(reframing.source.height),
    );
    let (ow, oh) = reframing.output;
    let even = |value: f64, least: u32| ((value / 2.0).round() * 2.0).max(f64::from(least)) as u32;
    let state = |frame: i64| {
        let at = i64::try_from(i128::from(frame) * 1_000_000 * den / num).unwrap_or(i64::MAX);
        let rect = final_window(
            reframing.reframe.as_ref(),
            &reframing.zooms,
            reframing.source,
            follow,
            Micros(at),
        );
        let scaled_w = even(sw * f64::from(ow) / rect.width, ow);
        let scaled_h = even(sh * f64::from(oh) / rect.height, oh);
        let x = (rect.x * f64::from(scaled_w) / sw)
            .round()
            .clamp(0.0, f64::from(scaled_w - ow)) as u32;
        let y = (rect.y * f64::from(scaled_h) / sh)
            .round()
            .clamp(0.0, f64::from(scaled_h - oh)) as u32;
        (scaled_w, scaled_h, x, y)
    };
    let mut moves: Vec<(i64, (u32, u32, u32, u32))> = Vec::new();
    for range in keep {
        for frame in range.start..range.end {
            let here = state(frame);
            if moves.last().map(|last| last.1) != Some(here) {
                moves.push((frame, here));
            }
        }
    }
    let (w0, h0, x0, y0) = moves.first().map_or((ow, oh, 0, 0), |first| first.1);
    let filters =
        format!("{SCALE_NAME}={w0}:{h0}:flags=bicubic,{CROP_NAME}={ow}:{oh}:{x0}:{y0}:exact=1");
    let filters = if reframing.colour.is_empty() {
        filters
    } else {
        format!("{filters},{}", reframing.colour)
    };
    if moves.len() <= 1 {
        return filters;
    }
    let rate_f = fps.num() as f64 / fps.den() as f64;
    let mut commands = String::new();
    for pair in moves.windows(2) {
        let (before, (frame, (w, h, x, y))) = (pair[0].1, pair[1]);
        let time = (frame as f64 - 0.5).max(0.0) / rate_f;
        let mut parts = Vec::new();
        if (w, h) != (before.0, before.1) {
            parts.push(format!("{SCALE_NAME} w {w}, {SCALE_NAME} h {h}"));
        }
        parts.push(format!("{CROP_NAME} x {x}, {CROP_NAME} y {y}"));
        commands.push_str(&format!("{time:.6} {};", parts.join(", ")));
    }
    format!("sendcmd=c='{commands}',{filters}")
}

/// A B-roll or a logo over the picture, in output time.
#[derive(Debug, Clone, Copy)]
pub struct Overlay<'a> {
    pub path: &'a Path,
    /// A still picture, shown for as long as it lasts on the timeline.
    pub image: bool,
    /// Where the overlay starts inside a video.
    pub trim_us: i64,
    pub start_us: i64,
    pub end_us: i64,
    /// Centre, as fractions of the width and height of the output.
    pub x: f32,
    pub y: f32,
    /// Width as a fraction of the width of the output.
    pub width: f32,
    pub opacity: f32,
    /// The matrix and the range a video is read with, by the names of the
    /// `scale` filter: those the preview shows it with
    /// ([`ae_media::file_colour`], ADR 0032, item 4). `None` for a still
    /// picture, which is RGB already.
    pub colour: Option<(&'static str, &'static str)>,
}

/// Output pad of the picture with the overlays laid over it.
const OVERLAID_LABEL: &str = "vover";

/// The inputs and the graph that lay `overlays` over `[{base}]`, the first
/// of them being input `first_input`, for an output of `width` pixels at
/// `rate` lasting `duration`. Overlays outside the output are left out.
/// Returns the inputs, the graph text (empty without overlays) and the
/// label of the result.
fn overlay_graph<'a>(
    overlays: &'a [Overlay<'a>],
    base: &str,
    first_input: usize,
    width: u32,
    rate: Rational,
    duration: Micros,
) -> (Vec<PictureInput<'a>>, String, String) {
    let mut inputs = Vec::new();
    let mut graph = String::new();
    let mut label = base.to_owned();
    let shown = overlays
        .iter()
        .filter(|overlay| overlay.start_us < duration.0 && overlay.end_us > overlay.start_us);
    for (index, overlay) in shown.enumerate() {
        let end_us = overlay.end_us.min(duration.0);
        let length = seconds(Micros(end_us - overlay.start_us));
        let options = if overlay.image {
            vec![
                "-loop".to_owned(),
                "1".to_owned(),
                "-framerate".to_owned(),
                format!("{}/{}", rate.num(), rate.den()),
                "-t".to_owned(),
                length,
            ]
        } else {
            vec![
                "-ss".to_owned(),
                seconds(Micros(overlay.trim_us)),
                "-t".to_owned(),
                length,
            ]
        };
        inputs.push(PictureInput {
            path: overlay.path,
            options,
        });
        // An even width in pixels; the height follows the proportions.
        let pixels =
            (((overlay.width.clamp(0.0, 1.0) * width as f32) / 2.0).round() as u32 * 2).max(2);
        let input = first_input + index;
        let next = format!("{OVERLAID_LABEL}{index}");
        let (start, end) = (seconds(Micros(overlay.start_us)), seconds(Micros(end_us)));
        // A video is turned into RGBA by its own description, rounded
        // exactly (ADR 0032, item 4 and its S18-T04 note): FFmpeg would
        // guess BT.601 for any unmarked one. A `setparams` on this input
        // would enter the colour negotiation of the whole graph.
        let read = overlay.colour.map_or(String::new(), |(matrix, range)| {
            format!(
                ":in_color_matrix={matrix}:in_range={range}:\
                 flags=bicubic+accurate_rnd+full_chroma_int"
            )
        });
        // `format=yuv420`: the base stays in YUV and only the layer is
        // converted, by the marks of the base; `auto` would take the whole
        // base to RGBA and back (ADR 0032, S18-T04 note on items 3 and 4).
        graph.push_str(&format!(
            ";\n[{input}:v]setpts=PTS-STARTPTS+{start}/TB,fps={num}/{den},scale={pixels}:-2{read},\
             format=rgba,colorchannelmixer=aa={opacity:.4}[{next}in];\n\
             [{label}][{next}in]overlay=x=W*{x:.6}-w/2:y=H*{y:.6}-h/2:\
             enable='between(t,{start},{end})':eof_action=pass:format=yuv420[{next}]\n",
            num = rate.num(),
            den = rate.den(),
            opacity = overlay.opacity.clamp(0.0, 1.0),
            x = overlay.x,
            y = overlay.y,
        ));
        label = next;
    }
    if !inputs.is_empty() {
        graph.push_str(&format!(";\n[{label}]format=yuv420p[{OVERLAID_LABEL}]\n"));
        label = OVERLAID_LABEL.to_owned();
    }
    (inputs, graph, label)
}

/// The voice chain applied to the sound (section 9.5).
#[derive(Debug, Clone, Copy)]
pub struct Voice<'a> {
    pub chain: &'a VoiceChain,
    /// The voice track after the high-pass filter and DeepFilterNet, as
    /// [`ae_audio::prepare_voice`] made it for the same chain.
    pub prepared: &'a Path,
}

/// Subtitles burnt into the picture by the same engine as the preview.
#[derive(Debug, Clone, Copy)]
pub struct Subtitles<'a> {
    pub scene: &'a Scene,
    /// The fonts the scene may use (TTF or OTF files).
    pub fonts: &'a [Vec<u8>],
}

/// Output pad of the picture with the subtitles laid over it.
const SUBTITLED_LABEL: &str = "vsub";
/// The picture of a segment at the size of the sequence.
const FITTED_LABEL: &str = "vfit";
/// The picture marked with its matrix and range before the burned layers.
const MARKED_LABEL: &str = "vbase";
/// The picture of an export of one video with the description it ends with.
const DESCRIBED_LABEL: &str = "vdesc";
/// The end of the sound of a segment: stereo, neither normalised nor
/// limited (ADR 0025, item 15).
const SEGMENT_STEREO: &str = "aformat=channel_layouts=stereo";

/// Refuses a scene whose template or block styles use a font family that
/// none of `fonts` provides, instead of drawing it with another font.
pub fn check_fonts(subtitles: &Subtitles<'_>) -> Result<(), ExportError> {
    let engine = Engine::new(subtitles.fonts.iter().cloned());
    let scene = subtitles.scene;
    let families = std::iter::once(&scene.template.style.font_family).chain(
        scene
            .captions
            .iter()
            .filter_map(|caption| caption.style.as_ref().map(|style| &style.font_family)),
    );
    for family in families {
        if !engine.has_family(family) {
            return Err(ExportError::MissingFont(family.clone()));
        }
    }
    Ok(())
}

/// Writes the subtitle frames of `subtitles` for `frames` output frames at
/// `rate`, `width` x `height` RGBA each. A frame that looks like the one
/// before (same block, same animation state) is sent again without being
/// drawn: most frames of a subtitle are.
fn write_subtitle_frames(
    subtitles: &Subtitles<'_>,
    width: u32,
    height: u32,
    rate: FrameRate,
    frames: i64,
    out: &mut dyn std::io::Write,
) -> std::io::Result<()> {
    let mut engine = Engine::new(subtitles.fonts.iter().cloned());
    let mut canvas = Canvas::new(width, height);
    let mut drawn = None;
    for frame in 0..frames {
        let at = rate
            .frame_start(frame)
            .ok_or_else(|| std::io::Error::other("frame time out of range"))?
            .0;
        let key = subtitles.scene.frame_key(at);
        if drawn.as_ref() != Some(&key) {
            canvas.clear();
            if key.is_some() {
                engine.render_scene(subtitles.scene, at, &mut canvas);
            }
            drawn = Some(key);
        }
        out.write_all(canvas.pixels())?;
    }
    out.flush()
}

/// Sample rate of the exported sound.
const SAMPLE_RATE: u32 = 48_000;
/// Fade at each side of a join: 10 ms, so a join never clicks.
const FADE_SAMPLES: u32 = 480;

fn seconds(time: Micros) -> String {
    let time = time.0.max(0);
    format!("{}.{:06}", time / 1_000_000, time % 1_000_000)
}

/// A gain in hundredths of a dB as FFmpeg reads it: `-0.50dB`.
fn decibels(gain_cdb: i32) -> String {
    // The sign is written apart: dividing -50 by 100 gives 0, which has none.
    let (sign, size) = (if gain_cdb < 0 { "-" } else { "" }, gain_cdb.unsigned_abs());
    format!("{sign}{}.{:02}dB", size / 100, size % 100)
}

/// The `volume` filters that apply `gains`, each active only inside its
/// stretch of the source.
fn gain_filters(gains: &[(SourceRange, i32)]) -> String {
    gains
        .iter()
        .filter(|(range, gain)| !range.is_empty() && *gain != 0)
        .map(|(range, gain)| {
            format!(
                "volume=volume={}:enable='between(t,{},{})'",
                decibels(*gain),
                seconds(range.start),
                seconds(range.end)
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[derive(Debug, Clone, Copy)]
pub struct ExportRequest<'a> {
    pub ffmpeg: &'a Path,
    pub ffprobe: &'a Path,
    pub input: &'a Path,
    /// Written atomically, and only if the result passes validation.
    pub output: &'a Path,
    pub info: &'a MediaInfo,
    pub flags: &'a MediaFlags,
    /// Which audio track to export, counted among the audio tracks.
    pub voice_track: u32,
    /// Encoders to try, best first.
    pub encoders: &'a [H264Encoder],
    /// Size, frame rate and quality of the picture.
    pub settings: ExportSettings,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExportReport {
    pub width: u32,
    pub height: u32,
    pub frame_rate: Rational,
    pub duration: Micros,
    pub encoder: H264Encoder,
    /// Where the picture is enlarged (ADR 0020, item 15).
    pub upscale: UpscaleReport,
}

/// Writes the subtitles of `scene` next to `output` as `<name>.srt`,
/// `<name>.vtt` and `<name>.ass` (the last sized `width` x `height`), each
/// atomically, and returns their paths. `input` is never overwritten.
pub fn write_subtitle_files(
    input: &Path,
    output: &Path,
    scene: &Scene,
    width: u32,
    height: u32,
) -> Result<Vec<PathBuf>, ExportError> {
    let files = [
        ("srt", ae_subtitles::formats::to_srt(scene)),
        ("vtt", ae_subtitles::formats::to_vtt(scene)),
        ("ass", ae_subtitles::formats::to_ass(scene, width, height)),
    ];
    let mut written = Vec::new();
    for (extension, text) in files {
        let path = output.with_extension(extension);
        if is_same_file(input, &path)? {
            return Err(ExportError::WouldOverwriteSource);
        }
        write_atomically(&path, |part| -> Result<(), ExportError> {
            Ok(std::fs::write(part, text.as_bytes())?)
        })?;
        written.push(path);
    }
    Ok(written)
}

/// Full path of a file that may not exist yet, with its folder resolved.
fn resolved(path: &Path) -> std::io::Result<PathBuf> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let parent = std::fs::canonicalize(parent.unwrap_or(Path::new(".")))?;
    Ok(parent.join(path.file_name().unwrap_or_default()))
}

/// True when both paths name the same file, even if only one of them exists
/// yet. Windows paths ignore case.
pub fn is_same_file(a: &Path, b: &Path) -> std::io::Result<bool> {
    let (a, b) = (resolved(a)?, resolved(b)?);
    if cfg!(windows) {
        Ok(a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase())
    } else {
        Ok(a == b)
    }
}

/// The plan of an export without edits, ending with the description of its
/// pixels (ADR 0032, items 5 to 7): the graph of [`plan`] and one
/// `setparams` after it.
fn described_plan(request: &ExportRequest<'_>) -> Result<TranscodePlan, ExportError> {
    let mut plan = plan(request)?;
    if let Some(video) = &request.info.video {
        plan.filter.push(',');
        plan.filter.push_str(&output_marks(
            video,
            request.flags.hdr.is_some(),
            plan.height,
        ));
    }
    Ok(plan)
}

/// Exports the source at its own size as H.264 + AAC, upright, SDR and with a
/// constant frame rate, and validates the result before putting it in place.
///
/// A source is never overwritten, and a file that fails validation never
/// reaches `request.output`.
pub fn export_unedited(
    request: &ExportRequest<'_>,
    cancel: &CancelToken,
    on_progress: impl FnMut(f32),
) -> Result<ExportReport, ExportError> {
    if let Some(parent) = request.output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if is_same_file(request.input, request.output)? {
        return Err(ExportError::WouldOverwriteSource);
    }
    let plan = described_plan(request)?;
    let (quality, bitrate_kbps) = request.settings.encoder_quality();
    let has_audio = request
        .info
        .audio
        .get(request.voice_track as usize)
        .is_some();
    let spec = EncodeSpec {
        ffmpeg: request.ffmpeg,
        input: request.input,
        info: request.info,
        plan: &plan,
        voice_track: request.voice_track,
        encoders: request.encoders,
        quality,
        // About 9 Mbit/s at 1080p30.
        bits_per_pixel: 0.145,
        gop_seconds: 2.0,
        b_frames: true,
        audio_kbps: 192,
        graph: None,
        overlay: None,
        audio_inputs: &[],
        picture_inputs: &[],
        audio_file: None,
        video_taps: &[],
        bitrate_kbps,
    };
    let expected = ExpectedOutput {
        width: plan.width,
        height: plan.height,
        frame_rate: plan.frame_rate,
        duration: request.info.duration,
        video_duration: request.info.video.as_ref().and_then(|video| video.duration),
        has_audio,
        loudness: None,
    };
    let encoder = write_atomically(request.output, |part| -> Result<H264Encoder, ExportError> {
        let encoder = encode_h264_mp4(&spec, part, cancel, on_progress)?;
        validate_export(request.ffmpeg, request.ffprobe, part, &expected)?;
        Ok(encoder)
    })?;
    Ok(ExportReport {
        width: plan.width,
        height: plan.height,
        frame_rate: plan.frame_rate,
        duration: request.info.duration,
        encoder,
        upscale: UpscaleReport::default(),
    })
}

/// Passes that correct the normalisation gain after the first measurement.
const LOUDNESS_CORRECTIONS: usize = 3;
/// A measured loudness this close to the target needs no correction, in LU.
const LOUDNESS_PRECISION_LU: f64 = 0.1;

/// The gain that brings a sound to `target` LUFS through the finishing
/// (gain and limiter), or `None` when nothing is loud enough to measure.
///
/// `measure(None)` measures the sound before the finishing; `measure(Some(
/// gain))` after the finishing with that gain. The first measurement gives
/// the gain; what the limiter takes away (or a rounding of the measurement)
/// is made up a few times at most: on very peaky sound each step gains less.
pub fn normalised_gain(
    target: f64,
    mut measure: impl FnMut(Option<f64>) -> Result<Option<f64>, ExportError>,
) -> Result<Option<f64>, ExportError> {
    let Some(measured) = measure(None)? else {
        return Ok(None);
    };
    let mut gain = normalization_gain(target, Some(measured));
    for _ in 0..LOUDNESS_CORRECTIONS {
        let Some(after) = measure(Some(gain))? else {
            break;
        };
        if (after - target).abs() <= LOUDNESS_PRECISION_LU {
            break;
        }
        gain = (gain + target - after).clamp(-MAX_GAIN_DB, MAX_GAIN_DB);
    }
    Ok(Some(gain))
}

/// The filters of the voice chain after the cuts, and the loudness the
/// export must then have.
///
/// The normalisation takes two passes over the sound alone (the graph
/// without the picture, which takes seconds): the first measures the cut
/// voice after the equaliser and the compressor, the next ones apply the gain
/// and the limiter and measure again, to correct the gain for what the
/// limiter took away. Both passes run exactly the filters of the export,
/// on two channels like the export, so what they measure is what is
/// encoded.
///
/// With `effects`, the voice is shaped and made stereo, the effects are added
/// and only then come the gain and the limiter; the measurements include the
/// effects. The result is (filters before the sum, filters after it, the
/// loudness to check); without effects the second is empty.
fn voice_filters(
    request: &ExportRequest<'_>,
    voice: &Voice<'_>,
    effects: Option<&Path>,
    (keep, rate): (&[FrameRange], FrameRate),
    gains: &str,
    finish: bool,
    cancel: &CancelToken,
) -> Result<(String, String, Option<ExpectedLoudness>), ExportError> {
    let join = |first: &str, second: &str| match (first.is_empty(), second.is_empty()) {
        (true, _) => second.to_owned(),
        (_, true) => first.to_owned(),
        _ => format!("{first},{second}"),
    };
    // The compressor threshold follows the voice as recorded.
    let voice_lufs = integrated_lufs(&measure_loudness(
        request.ffmpeg,
        voice.prepared,
        0,
        cancel,
    )?);
    let shaping = voice.chain.shaping_filters(voice_lufs);
    let target = voice.chain.target_lufs();

    let mut graph_name = request.output.as_os_str().to_os_string();
    graph_name.push(".audio.txt");
    let graph_file = PathBuf::from(graph_name);
    // Before the sum: the shaping, in stereo when effects are added. After
    // it: the finishing for a gain.
    let pre_mix = match effects {
        Some(_) => join(&shaping, TO_STEREO),
        None => shaping.clone(),
    };
    let finishing = |gain: f64| match effects {
        Some(_) => finishing_filters_stereo(gain),
        None => finishing_filters(gain),
    };
    // Measures the voice, or the sum of the voice and the effects, with
    // `finish` after the shaping (or after the sum).
    let measure = |finish: &str| -> Result<Option<f64>, ExportError> {
        let (post, after) = match effects {
            Some(_) => (pre_mix.clone(), join(finish, MEASURE_FILTERS)),
            None => (
                join(&pre_mix, &join(finish, MEASURE_FILTERS)),
                String::new(),
            ),
        };
        let graph = build_cut_graph_from(
            keep,
            rate,
            SAMPLE_RATE,
            FADE_SAMPLES,
            &GraphSources {
                video_pad: None,
                video_filters: "",
                video_source_filters: "",
                audio_pad: Some("0:a"),
                audio_filters: gains,
                audio_post_filters: &post,
                audio_mix: effects.map(|_| AudioMix {
                    pad: "1:a",
                    after: &after,
                }),
            },
        )?;
        std::fs::write(&graph_file, &graph.filter)?;
        let mut inputs = vec![voice.prepared];
        inputs.extend(effects);
        let loudness = measure_graph(request.ffmpeg, &inputs, &graph_file, AUDIO_LABEL, cancel);
        ae_media::remove_leftover(&graph_file);
        Ok(integrated_lufs(&loudness?))
    };
    let filters = |gain: f64| match effects {
        Some(_) => (pre_mix.clone(), finishing(gain)),
        None => (join(&pre_mix, &finishing(gain)), String::new()),
    };

    // A segment of a sequence: the shaping only, in stereo; the finishing
    // comes after the join, on the whole sequence (ADR 0025, item 15).
    if !finish {
        return Ok(match effects {
            Some(_) => (pre_mix, SEGMENT_STEREO.to_owned(), None),
            None => (join(&pre_mix, TO_STEREO), String::new(), None),
        });
    }
    let first = match effects {
        Some(_) => "",
        None => TO_STEREO,
    };
    let gain = normalised_gain(target, |gain| match gain {
        None => measure(first),
        Some(gain) => measure(&finishing(gain)),
    })?;
    let Some(gain) = gain else {
        // Nothing loud enough to measure: no gain, and no target to check.
        let (pre, post) = filters(0.0);
        return Ok((pre, post, None));
    };
    let expected = ExpectedLoudness {
        integrated_mlufs: (target * 1000.0).round() as i32,
        max_true_peak_mdbtp: (MAX_TRUE_PEAK_DBTP * 1000.0).round() as i32,
        window: None,
    };
    let (pre, post) = filters(gain);
    Ok((pre, post, Some(expected)))
}

/// Exports the source with `edits` applied: the cut stretches removed, with
/// a short fade at each join, and the gains applied. Like
/// [`export_unedited`], the result is validated before it is put in place
/// and a source is never overwritten.
///
/// Without cuts and gains this is exactly [`export_unedited`].
pub fn export_edited(
    request: &ExportRequest<'_>,
    edits: &Edits<'_>,
    cancel: &CancelToken,
    on_progress: impl FnMut(f32),
) -> Result<ExportReport, ExportError> {
    export_with(request, edits, None, cancel, on_progress)
}

/// What makes an export a segment of a sequence (ADR 0025, item 14).
#[derive(Debug, Clone, Copy)]
pub struct Segment<'a> {
    /// The size of the sequence: the picture is scaled to fit and centred,
    /// with black bars, after everything else.
    pub size: (u32, u32),
    /// Where the sound goes: a WAV of 32-bit float samples at 48 kHz in
    /// stereo, shaped but neither normalised nor limited. Not written when
    /// the video has no sound and no effects. It has every frame of the
    /// picture before `hold` and `keep`: the sequence cuts it.
    pub sound: &'a Path,
    /// Frames the first and the last frame of the picture are repeated,
    /// before and after it: the part of a handle the video does not have
    /// (ADR 0030, item 6).
    pub hold: (i64, i64),
    /// The frames `[start, end)` of the picture, `hold` included, that go to
    /// `request.output`; all of them when `None` (ADR 0030, item 8).
    pub keep: Option<(i64, i64)>,
    /// Other stretches of frames, counted as `keep`, written without loss to
    /// their own files: the handles of the transitions.
    pub taps: &'a [SegmentTap<'a>],
    /// The overlays of the sequence over the frames that go to
    /// `request.output`, after the fit and `keep`, never in the taps
    /// (ADR 0031, item 11).
    pub overlays: &'a [SequenceSlice<'a>],
}

/// The part of an overlay of the sequence that falls on one piece of the
/// export (ADR 0031, items 11 and 12, amended): a still picture laid over
/// the frames `frames` of the piece, its opacity set on each frame by
/// `alpha`, an FFmpeg expression in `T`, the time of the frame in the
/// piece.
#[derive(Debug, Clone)]
pub struct SequenceSlice<'a> {
    /// A picture of the user, or a text drawn at the size of the sequence.
    pub path: &'a Path,
    /// The centre, as fractions of the frame of the sequence.
    pub x: f32,
    pub y: f32,
    /// The width, as a fraction of the frame of the sequence; `None` keeps
    /// the size of the picture (a text, drawn at the size of the frame).
    pub width: Option<f32>,
    pub alpha: String,
    /// The frames `[first, end)` of the piece the slice is shown on.
    pub frames: (i64, i64),
}

/// The opacity of an overlay of the sequence on each frame of a piece, as
/// an FFmpeg expression in `T`, the time of the frame in the piece: the
/// formula of [`ae_core::sequence::overlay_alpha`] with the middle of the
/// frame at `T + (first + ½) / rate`, where `first` is the frame of the
/// program the piece starts on. `program_us` is the span of the overlay in
/// the program and `fades_us` its fades.
pub fn slice_alpha(
    program_us: (i64, i64),
    fades_us: (i64, i64),
    opacity: f64,
    first: i64,
    rate: Rational,
) -> String {
    let middle = format!(
        "(T+{:.9})",
        (first as f64 + 0.5) * rate.den() as f64 / rate.num() as f64
    );
    let (start, end) = (program_us.0 as f64 / 1e6, program_us.1 as f64 / 1e6);
    let mut expression = format!("{opacity:.6}");
    if fades_us.0 > 0 {
        expression.push_str(&format!(
            "*min(1,({middle}-{start:.9})/{:.9})",
            fades_us.0 as f64 / 1e6
        ));
    }
    if fades_us.1 > 0 {
        expression.push_str(&format!(
            "*min(1,({end:.9}-{middle})/{:.9})",
            fades_us.1 as f64 / 1e6
        ));
    }
    format!("clip({expression},0,1)")
}

/// The colour of the picture of a piece under the overlays of the sequence
/// (ADR 0031, item 23, amended): the matrix and the range its colour chain
/// read the source with ([`source_colour`], by the names of `scale`), and
/// the marks of its segment ([`segment_marks`]).
#[derive(Debug, Clone, Copy)]
pub struct SliceColour<'a> {
    pub matrix: &'a str,
    pub range: &'a str,
    pub marks: &'a str,
}

/// The name `setparams` gives the matrix `scale` calls `matrix`.
fn colorspace_mark(matrix: &str) -> &'static str {
    match matrix {
        "bt601" => "smpte170m",
        "bt2020" => "bt2020nc",
        "fcc" => "fcc",
        "smpte240m" => "smpte240m",
        _ => "bt709",
    }
}

/// The mark of the pixels of `video` before the burned layers (ADR 0032,
/// item 3): `overlay` converts an RGBA picture by the marks of its base,
/// and reads an unmarked base as BT.601.
fn base_marks(video: &ae_core::media::VideoStream, hdr: bool) -> String {
    let (matrix, range) = source_colour(video, hdr);
    format!(
        "setparams=colorspace={}:range={range}",
        colorspace_mark(matrix)
    )
}

/// The step that marks the picture before its burned layers, when it has
/// any (ADR 0032, items 3 and 7): without layers the graph keeps going
/// from the cut picture as before.
fn marked_base(video: &ae_core::media::VideoStream, hdr: bool, layered: bool) -> Option<String> {
    layered.then(|| {
        format!(
            ";\n[{VIDEO_LABEL}]{}[{MARKED_LABEL}]\n",
            base_marks(video, hdr)
        )
    })
}

/// The description an export of one video ends with (ADR 0032, items 5
/// and 6): that of its source, as every segment of a sequence ends. When
/// the source does not say its matrix and the export is `lines` high, a
/// reader that guesses by the height would read the pixels with another
/// matrix: the export then says the matrix of its pixels.
fn output_marks(video: &ae_core::media::VideoStream, hdr: bool, lines: u32) -> String {
    let marks = segment_marks(video, hdr);
    let (matrix, _) = source_colour(video, hdr);
    if !marks.contains(":colorspace=unknown:") || unmarked_matrix(lines) == matrix {
        return marks;
    }
    marks
        .replacen(
            ":colorspace=unknown:",
            &format!(":colorspace={}:", colorspace_mark(matrix)),
            1,
        )
        .replacen("setparams=range=unknown:", "setparams=range=tv:", 1)
}

/// Lays `slices` over the picture `base` of a piece of `piece_frames`
/// frames at `rate`, in order; the pictures are inputs from `first_input`
/// on. The commands of each slice go to a file next to `prefix`. Returns
/// the inputs, the graph and its last label: `base` when there is no slice.
///
/// Three rules make the picture the one the preview shows (ADR 0031, item
/// 23, amended). The base is marked with the matrix and the range of its
/// pixels before the overlays: `overlay` converts an RGBA picture by the
/// marks of the base, and an unmarked base is read as BT.601. The marks of
/// the segment come back after them, so that every segment says the same
/// for the join by copy. The corner of a picture is the even pixel at or
/// below its place, where `overlay` puts it on a 4:2:0 frame anyway, made
/// explicit for the preview to repeat. A picture is scaled bilinear with
/// its alpha premultiplied, as the browser scales it.
pub fn sequence_slice_graph<'a>(
    slices: &'a [SequenceSlice<'a>],
    base: &str,
    first_input: usize,
    (frame_width, piece_frames, rate): (u32, i64, Rational),
    prefix: &Path,
    colour: SliceColour<'_>,
) -> std::io::Result<(Vec<PictureInput<'a>>, String, String)> {
    let mut inputs = Vec::new();
    let mut graph = String::new();
    let mut label = base.to_owned();
    for (index, slice) in slices.iter().enumerate() {
        let (first, end) = slice.frames;
        if end <= first {
            continue;
        }
        if inputs.is_empty() {
            graph.push_str(&format!(
                ";\n[{label}]setparams=colorspace={}:range={}[sovbase]\n",
                colorspace_mark(colour.matrix),
                colour.range
            ));
            label = "sovbase".to_owned();
        }
        // One frame more than the piece: the last frame never repeats a
        // stale opacity.
        let length = Micros(
            i64::try_from(
                i128::from(piece_frames + 1) * i128::from(rate.den()) * 1_000_000
                    / i128::from(rate.num()),
            )
            .unwrap_or(i64::MAX),
        );
        inputs.push(PictureInput {
            path: slice.path,
            options: vec![
                "-loop".to_owned(),
                "1".to_owned(),
                "-framerate".to_owned(),
                format!("{}/{}", rate.num(), rate.den()),
                "-t".to_owned(),
                seconds(length),
            ],
        });
        // The instance name: `sendcmd` with the name of the filter would
        // reach every `colorchannelmixer` of the graph.
        let name = format!("sov{index}");
        let mut commands_name = prefix.as_os_str().to_os_string();
        commands_name.push(format!(".{name}.txt"));
        let commands = PathBuf::from(commands_name);
        std::fs::write(
            &commands,
            format!(
                "0-86400 [expr] colorchannelmixer@{name} aa '{}';\n",
                slice.alpha
            ),
        )?;
        let scale = slice.width.map_or(String::new(), |width| {
            let pixels =
                (((width.clamp(0.0, 1.0) * frame_width as f32) / 2.0).round() as u32 * 2).max(2);
            format!(
                "premultiply=inplace=1,scale={pixels}:-2:flags=bilinear,unpremultiply=inplace=1,"
            )
        });
        let next = format!("{name}out");
        graph.push_str(&format!(
            ";\n[{input}:v]format=rgba,{scale}sendcmd=f={commands},\
             colorchannelmixer@{name}=aa=0[{name}in];\n\
             [{label}][{name}in]overlay=x=2*floor((W*{x:.6}-w/2)/2):y=2*floor((H*{y:.6}-h/2)/2):\
             enable='between(n,{first},{last})':eof_action=pass:format=yuv420[{next}]\n",
            input = first_input + inputs.len() - 1,
            commands = filter_path(&commands),
            x = slice.x,
            y = slice.y,
            last = end - 1,
        ));
        label = next;
    }
    if !inputs.is_empty() {
        graph.push_str(&format!(
            ";\n[{label}]format=yuv420p,{}[{SEQUENCE_OVERLAID_LABEL}]\n",
            colour.marks
        ));
        label = SEQUENCE_OVERLAID_LABEL.to_owned();
    }
    Ok((inputs, graph, label))
}

/// The picture of a piece with the overlays of the sequence over it.
const SEQUENCE_OVERLAID_LABEL: &str = "vseq";

/// A stretch of the frames of a segment written without loss to `output`;
/// see [`Segment::taps`].
#[derive(Debug, Clone, Copy)]
pub struct SegmentTap<'a> {
    pub frames: (i64, i64),
    pub output: &'a Path,
}

/// Label of the picture of a segment once cut to its frames.
const KEPT_LABEL: &str = "kept";

/// Exports one clip of a sequence: like [`export_edited`], at the size of
/// the sequence, the picture alone in `request.output` and the sound in
/// `segment.sound`. The opener and the closer are not played here: the
/// sequence plays them once.
pub fn export_segment(
    request: &ExportRequest<'_>,
    edits: &Edits<'_>,
    segment: &Segment<'_>,
    cancel: &CancelToken,
    on_progress: impl FnMut(f32),
) -> Result<ExportReport, ExportError> {
    if is_same_file(request.input, segment.sound)? {
        return Err(ExportError::WouldOverwriteSource);
    }
    export_with(request, edits, Some(segment), cancel, on_progress)
}

fn export_with(
    request: &ExportRequest<'_>,
    edits: &Edits<'_>,
    segment: Option<&Segment<'_>>,
    cancel: &CancelToken,
    on_progress: impl FnMut(f32),
) -> Result<ExportReport, ExportError> {
    let finish = segment.is_none();
    let has_cuts = edits.cuts.output_duration() != edits.cuts.source_duration();
    let gains = gain_filters(edits.gains);
    let subtitles = edits
        .subtitles
        .filter(|subtitles| !subtitles.scene.captions.is_empty());
    if finish
        && !has_cuts
        && gains.is_empty()
        && subtitles.is_none()
        && edits.voice.is_none()
        && edits.sound.is_none()
        && edits.effects.is_none()
        && edits.overlays.is_empty()
        && edits.framing.is_none()
        && edits.bumpers.is_empty()
    {
        return export_unedited(request, cancel, on_progress);
    }
    if let Some(subtitles) = &subtitles {
        check_fonts(subtitles)?;
    }
    if let Some(parent) = request.output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if is_same_file(request.input, request.output)? {
        return Err(ExportError::WouldOverwriteSource);
    }
    for overlay in edits.overlays {
        if is_same_file(overlay.path, request.output)? {
            return Err(ExportError::WouldOverwriteSource);
        }
    }
    for bumper in [edits.bumpers.intro, edits.bumpers.outro]
        .into_iter()
        .flatten()
    {
        if is_same_file(bumper.path, request.output)? {
            return Err(ExportError::WouldOverwriteSource);
        }
    }
    let reframing = match &edits.framing {
        Some(framing) => Some(reframing(request, framing, edits.cuts)?),
        None => None,
    };
    let plan = match &reframing {
        Some(reframing) => reframing.plan.clone(),
        None => plan(request)?,
    };
    let (quality, bitrate_kbps) = request.settings.encoder_quality();
    let video = request.info.video.as_ref().ok_or(MediaError::NoVideo)?;
    let audio = request.info.audio.get(request.voice_track as usize);
    let rate = FrameRate::try_from(plan.frame_rate)
        .map_err(|error| ExportError::Validation(error.to_string()))?;

    let keep: Vec<FrameRange> = edits
        .cuts
        .kept_frames(rate)
        .into_iter()
        .map(|span| FrameRange {
            start: span.start,
            end: span.end,
        })
        .collect();
    if keep.is_empty() {
        return Err(ExportError::NothingToExport);
    }
    let video_pad = format!("0:{}", video.index);
    // An external recorder gives the video a sound even when the camera
    // recorded none.
    let has_sound = audio.is_some() || edits.sound.is_some();
    // The voice chain needs a voice: without a sound track there is none.
    let voice = edits.voice.filter(|_| has_sound);
    // The file the sound comes from, when it is not the camera's track:
    // the prepared voice, or the external sound as it is.
    let sound_file = voice.map(|voice| voice.prepared).or(edits.sound);
    let effects = edits.effects;
    // Inputs after the source: the subtitles (on stdin), the prepared voice,
    // the effects bus.
    let voice_input = 1 + usize::from(subtitles.is_some());
    let effects_pad = format!("{}:a", voice_input + usize::from(sound_file.is_some()));
    let (pre_mix, post_mix, loudness) = match (&voice, audio) {
        (Some(voice), _) => voice_filters(
            request,
            voice,
            effects,
            (&keep, rate),
            &gains,
            finish,
            cancel,
        )?,
        // No voice chain: the sum goes through the limiter, with no target.
        (None, _) if has_sound && effects.is_some() => (
            "aformat=channel_layouts=stereo".to_owned(),
            if finish {
                finishing_filters_stereo(0.0)
            } else {
                SEGMENT_STEREO.to_owned()
            },
            None,
        ),
        _ => (String::new(), String::new(), None),
    };
    let audio_pad = match sound_file {
        Some(_) => Some(format!("{voice_input}:a")),
        None => audio.map(|audio| format!("0:{}", audio.index)),
    };
    let crop = match (&reframing, &edits.framing) {
        (Some(reframing), Some(framing)) => crop_filter(reframing, framing.follow, &keep, rate),
        _ => String::new(),
    };
    let graph = build_cut_graph_from(
        &keep,
        rate,
        SAMPLE_RATE,
        FADE_SAMPLES,
        &GraphSources {
            video_pad: Some(&video_pad),
            video_filters: &plan.filter,
            video_source_filters: &crop,
            audio_pad: audio_pad.as_deref(),
            audio_filters: &gains,
            audio_post_filters: &pre_mix,
            audio_mix: effects.filter(|_| has_sound).map(|_| AudioMix {
                pad: &effects_pad,
                after: &post_mix,
            }),
        },
    )?;
    let frame = i128::from(plan.frame_rate.den()) * 1_000_000;
    let duration = Micros(
        i64::try_from(i128::from(graph.total_frames) * frame / i128::from(plan.frame_rate.num()))
            .unwrap_or(i64::MAX),
    );

    // The subtitles come in as input 1 and are laid over the cut picture,
    // in output time. `eof_action=pass`: should the frames end early, the
    // picture goes on (the writer's error then fails the export).
    let mut filter = graph.filter;
    // A picture without sound: the effects are the whole sound.
    if !has_sound && effects.is_some() {
        filter.push_str(&format!(
            ";\n[{effects_pad}]{}[{AUDIO_LABEL}]\n",
            if finish {
                finishing_filters_stereo(0.0)
            } else {
                SEGMENT_STEREO.to_owned()
            }
        ));
    }
    // The overlays (B-roll, logo) come after the sound files, over the cut
    // picture and under the subtitles.
    let audio_count = usize::from(sound_file.is_some()) + usize::from(effects.is_some());
    // The base says the matrix and the range of its pixels before the
    // first burned layer (ADR 0032, item 3).
    let layered = subtitles.is_some() || !edits.overlays.is_empty();
    let base = match marked_base(video, request.flags.hdr.is_some(), layered) {
        Some(step) => {
            filter.push_str(&step);
            MARKED_LABEL
        }
        None => VIDEO_LABEL,
    };
    let (picture_inputs, overlaid, under_subtitles) = overlay_graph(
        edits.overlays,
        base,
        voice_input + audio_count,
        plan.width,
        plan.frame_rate,
        duration,
    );
    filter.push_str(&overlaid);
    let video_label = match subtitles {
        Some(_) => {
            filter.push_str(&format!(
                ";\n[{under_subtitles}][1:v]overlay=0:0:eof_action=pass:format=yuv420,format=yuv420p[{SUBTITLED_LABEL}]\n"
            ));
            SUBTITLED_LABEL.to_owned()
        }
        None => under_subtitles,
    };
    // An export of one video ends with the description of its source
    // (ADR 0032, items 5 and 6); a segment ends with it after the fit.
    let video_label = match segment {
        Some(_) => video_label,
        None => {
            filter.push_str(&format!(
                ";\n[{video_label}]{}[{DESCRIBED_LABEL}]\n",
                output_marks(video, request.flags.hdr.is_some(), plan.height)
            ));
            DESCRIBED_LABEL.to_owned()
        }
    };
    // A segment is brought to the size of the sequence after everything
    // else, its captions included (ADR 0025, item 14).
    let (width, height, video_label) = match segment {
        Some(segment) => {
            let (width, height) = segment.size;
            filter.push_str(&format!(
                ";\n[{video_label}]{},{}[{FITTED_LABEL}]\n",
                fit_filter(width, height),
                segment_marks(video, request.flags.hdr.is_some())
            ));
            (width, height, FITTED_LABEL.to_owned())
        }
        None => (plan.width, plan.height, video_label),
    };
    // The opener and the closer go around everything else, the subtitles
    // included; their inputs come after the overlays'.
    let has_audio = has_sound || effects.is_some();
    let mut picture_inputs = picture_inputs;
    let no_bumpers = Bumpers::default();
    let bumped = bumper_graph(
        if finish { &edits.bumpers } else { &no_bumpers },
        voice_input + audio_count + picture_inputs.len(),
        (width, height),
        plan.frame_rate,
        &video_label,
        has_audio.then_some(AUDIO_LABEL),
    );
    let frames_to_micros = |frames: i64| {
        Micros(
            i64::try_from(i128::from(frames) * frame / i128::from(plan.frame_rate.num()))
                .unwrap_or(i64::MAX),
        )
    };
    let (video_label, audio_label, program_window, duration) = match bumped {
        Some(bumped) => {
            filter.push_str(&bumped.filter);
            picture_inputs.extend(bumped.inputs);
            let before = bumped.before_frames;
            let total = before + graph.total_frames + bumped.after_frames;
            (
                BUMPED_VIDEO.to_owned(),
                has_audio.then_some(BUMPED_AUDIO),
                Some((
                    frames_to_micros(before),
                    frames_to_micros(before + graph.total_frames),
                )),
                frames_to_micros(total),
            )
        }
        None => (
            video_label,
            has_audio.then_some(AUDIO_LABEL),
            None,
            duration,
        ),
    };
    // A segment around a transition: its handles held where the video has
    // none, its own frames to the MP4 and the frames of its windows to
    // their own files (ADR 0030, item 8).
    let mut tap_labels = Vec::new();
    let (video_label, duration, piece_frames) = match segment {
        Some(segment)
            if segment.keep.is_some() || !segment.taps.is_empty() || segment.hold != (0, 0) =>
        {
            let (front, back) = (segment.hold.0.max(0), segment.hold.1.max(0));
            let held = graph.total_frames + front + back;
            let (start, end) = segment.keep.unwrap_or((0, held));
            if start < 0 || end > held || end <= start {
                return Err(ExportError::Validation(format!(
                    "the frames {start} to {end} are not in a segment of {held}"
                )));
            }
            let mut chain = format!(";\n[{video_label}]");
            if front > 0 {
                chain.push_str(&format!("tpad=start={front}:start_mode=clone,"));
            }
            if back > 0 {
                chain.push_str(&format!("tpad=stop={back}:stop_mode=clone,"));
            }
            chain.push_str(&format!("split={}[cut0]", 1 + segment.taps.len()));
            for index in 0..segment.taps.len() {
                chain.push_str(&format!("[cut{}]", index + 1));
            }
            let trim = |from: &str, (first, last): (i64, i64), to: &str| {
                format!(
                    ";\n[{from}]trim=start_frame={first}:end_frame={last},setpts=PTS-STARTPTS[{to}]"
                )
            };
            chain.push_str(&trim("cut0", (start, end), KEPT_LABEL));
            for (index, tap) in segment.taps.iter().enumerate() {
                let (first, last) = tap.frames;
                if first < 0 || last > held || last <= first {
                    return Err(ExportError::Validation(format!(
                        "the frames {first} to {last} are not in a segment of {held}"
                    )));
                }
                let label = format!("tap{index}");
                chain.push_str(&trim(&format!("cut{}", index + 1), tap.frames, &label));
                tap_labels.push(label);
            }
            chain.push('\n');
            filter.push_str(&chain);
            (
                KEPT_LABEL.to_owned(),
                frames_to_micros(end - start),
                end - start,
            )
        }
        _ => (video_label, duration, graph.total_frames),
    };
    // The overlays of the sequence, over the frames that stay (ADR 0031,
    // item 11).
    let video_label = match segment {
        Some(segment) if !segment.overlays.is_empty() => {
            let hdr = request.flags.hdr.is_some();
            let (matrix, range) = source_colour(video, hdr);
            let marks = segment_marks(video, hdr);
            let (inputs, slices, label) = sequence_slice_graph(
                segment.overlays,
                &video_label,
                voice_input + audio_count + picture_inputs.len(),
                (width, piece_frames, plan.frame_rate),
                request.output,
                SliceColour {
                    matrix,
                    range,
                    marks: &marks,
                },
            )?;
            filter.push_str(&slices);
            picture_inputs.extend(inputs);
            label
        }
        _ => video_label,
    };
    let video_taps: Vec<ae_media::VideoTap<'_>> = match segment {
        Some(segment) => segment
            .taps
            .iter()
            .zip(&tap_labels)
            .map(|(tap, label)| ae_media::VideoTap {
                label,
                output: tap.output,
            })
            .collect(),
        None => Vec::new(),
    };
    let loudness = loudness.map(|loudness| ExpectedLoudness {
        window: program_window,
        ..loudness
    });
    // The captions are drawn at the size of the video's own picture, under
    // the bars of a segment.
    let (frame_width, frame_height) = (plan.width, plan.height);
    let total_frames = graph.total_frames;
    let write = |out: &mut dyn std::io::Write| match &subtitles {
        Some(subtitles) => write_subtitle_frames(
            subtitles,
            frame_width,
            frame_height,
            rate,
            total_frames,
            out,
        ),
        None => Ok(()),
    };
    let overlay = subtitles.map(|_| OverlayInput {
        width: frame_width,
        height: frame_height,
        frame_rate: plan.frame_rate,
        write: &write,
    });

    // The graph goes in a file next to the output and is removed afterwards.
    let mut graph_name = request.output.as_os_str().to_os_string();
    graph_name.push(".graph.txt");
    let graph_file = PathBuf::from(graph_name);
    std::fs::write(&graph_file, &filter)?;

    let audio_inputs: Vec<&Path> = sound_file.into_iter().chain(effects).collect();
    let spec = EncodeSpec {
        ffmpeg: request.ffmpeg,
        input: request.input,
        info: request.info,
        plan: &plan,
        voice_track: request.voice_track,
        encoders: request.encoders,
        quality,
        // About 9 Mbit/s at 1080p30.
        bits_per_pixel: 0.145,
        gop_seconds: 2.0,
        b_frames: true,
        audio_kbps: 192,
        graph: Some(GraphArgs {
            file: &graph_file,
            video_label: &video_label,
            audio_label,
            output_duration: duration,
        }),
        overlay,
        audio_inputs: &audio_inputs,
        picture_inputs: &picture_inputs,
        audio_file: segment.map(|segment| segment.sound),
        video_taps: &video_taps,
        bitrate_kbps,
    };
    let expected = ExpectedOutput {
        width,
        height,
        frame_rate: plan.frame_rate,
        duration,
        video_duration: Some(duration),
        // The sound of a segment is in its own file.
        has_audio: has_audio && finish,
        loudness,
    };
    let result = write_atomically(request.output, |part| -> Result<H264Encoder, ExportError> {
        let encoder = encode_h264_mp4(&spec, part, cancel, on_progress)?;
        validate_export(request.ffmpeg, request.ffprobe, part, &expected)?;
        Ok(encoder)
    });
    ae_media::remove_leftover(&graph_file);
    Ok(ExportReport {
        width,
        height,
        frame_rate: plan.frame_rate,
        duration,
        encoder: result?,
        upscale: reframing
            .map(|reframing| reframing.upscale)
            .unwrap_or_default(),
    })
}

/// What [`export_caption_video`] wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptionVideoReport {
    pub width: u32,
    pub height: u32,
    pub frame_rate: Rational,
    pub frames: i64,
    pub duration: Micros,
}

/// Exports the subtitles of `edits` alone, as a ProRes 4444 video with
/// alpha (ADR 0022, items 7 to 9), to lay over the edited video in another
/// editor. Its frames are the ones [`export_edited`] burns in: same engine,
/// same size, same rate and the same number of frames as the edited
/// program. Openers and closers are not in it.
///
/// The RGBA of the engine is straight, not premultiplied, and becomes
/// `yuva444p10le` with the BT.709 matrix and the limited range, which the
/// file is tagged with. `request.output` should end in `.mov`.
pub fn export_caption_video(
    request: &ExportRequest<'_>,
    edits: &Edits<'_>,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(f32),
) -> Result<CaptionVideoReport, ExportError> {
    let subtitles = edits
        .subtitles
        .filter(|subtitles| !subtitles.scene.captions.is_empty())
        .ok_or(ExportError::NoCaptions)?;
    check_fonts(&subtitles)?;
    if let Some(parent) = request.output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if is_same_file(request.input, request.output)? {
        return Err(ExportError::WouldOverwriteSource);
    }
    // The size and rate of the edited export, framing included.
    let plan = match &edits.framing {
        Some(framing) => reframing(request, framing, edits.cuts)?.plan,
        None => plan(request)?,
    };
    let rate = FrameRate::try_from(plan.frame_rate)
        .map_err(|error| ExportError::Validation(error.to_string()))?;
    let frames: i64 = edits
        .cuts
        .kept_frames(rate)
        .iter()
        .map(|span| span.end - span.start)
        .sum();
    if frames == 0 {
        return Err(ExportError::NothingToExport);
    }
    let (width, height) = (plan.width, plan.height);
    let duration = rate
        .frame_start(frames)
        .ok_or(ExportError::InvalidFrameRate)?;
    let rational = |rate: Rational| format!("{}/{}", rate.num(), rate.den());
    let write = |out: &mut dyn std::io::Write| {
        write_subtitle_frames(&subtitles, width, height, rate, frames, out)
    };
    let total = frames.max(1) as f32;
    write_atomically(request.output, |part| -> Result<(), ExportError> {
        let args: Vec<std::ffi::OsString> = [
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &format!("{width}x{height}"),
            "-framerate",
            &rational(plan.frame_rate),
            "-i",
            "pipe:0",
            "-vf",
            "scale=out_color_matrix=bt709:out_range=tv:flags=accurate_rnd+full_chroma_int,format=yuva444p10le",
            "-c:v",
            "prores_ks",
            "-profile:v",
            "4444",
            "-vendor",
            "apl0",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-colorspace",
            "bt709",
            "-color_range",
            "tv",
            "-f",
            "mov",
        ]
        .iter()
        .map(std::ffi::OsString::from)
        .chain(std::iter::once(part.as_os_str().to_os_string()))
        .collect();
        encode_frames(request.ffmpeg, args, &write, cancel, |progress| {
            on_progress((progress.frame as f32 / total).min(1.0));
        })?;
        check_caption_video(request.ffprobe, part, width, height, rate, duration)
    })?;
    on_progress(1.0);
    Ok(CaptionVideoReport {
        width,
        height,
        frame_rate: plan.frame_rate,
        frames,
        duration,
    })
}

/// The written caption video is ProRes with alpha, of the right size and
/// within a frame of the right length.
fn check_caption_video(
    ffprobe: &Path,
    file: &Path,
    width: u32,
    height: u32,
    rate: FrameRate,
    duration: Micros,
) -> Result<(), ExportError> {
    let info = ae_media::probe(ffprobe, file)?;
    let video = info
        .video
        .as_ref()
        .ok_or_else(|| ExportError::Validation("the caption video has no picture".into()))?;
    let alpha = video
        .pix_fmt
        .as_deref()
        .is_some_and(|format| format.starts_with("yuva444"));
    if video.codec != "prores" || !alpha {
        return Err(ExportError::Validation(format!(
            "the caption video is {} {:?}, not ProRes with alpha",
            video.codec, video.pix_fmt
        )));
    }
    if (video.width, video.height) != (width, height) {
        return Err(ExportError::Validation(format!(
            "the caption video is {}x{}, not {width}x{height}",
            video.width, video.height
        )));
    }
    let frame = rate.frame_start(1).unwrap_or(Micros(1_000_000));
    let length = video.duration.unwrap_or(info.duration);
    if (length.0 - duration.0).abs() > frame.0 {
        return Err(ExportError::Validation(format!(
            "the caption video lasts {} us, not {} us",
            length.0, duration.0
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gains_become_volume_filters_limited_to_their_stretch() {
        let gains = [
            (
                SourceRange::new(Micros(11_663_083), Micros(12_013_083)),
                -1200,
            ),
            (SourceRange::new(Micros(500_000), Micros(750_000)), -1550),
            // Nothing to do: no gain, or no time.
            (SourceRange::new(Micros(1), Micros(2)), 0),
            (SourceRange::new(Micros(9), Micros(9)), -600),
        ];
        assert_eq!(
            gain_filters(&gains),
            "volume=volume=-12.00dB:enable='between(t,11.663083,12.013083)',\
             volume=volume=-15.50dB:enable='between(t,0.500000,0.750000)'"
        );
        assert_eq!(gain_filters(&[]), "");
    }

    #[test]
    fn a_gain_under_one_decibel_keeps_its_sign() {
        assert_eq!(decibels(-50), "-0.50dB");
        assert_eq!(decibels(-1), "-0.01dB");
        assert_eq!(decibels(-99), "-0.99dB");
        assert_eq!(decibels(-100), "-1.00dB");
        assert_eq!(decibels(50), "0.50dB");
        assert_eq!(decibels(150), "1.50dB");
        assert_eq!(decibels(i32::MIN), "-21474836.48dB");
        let range = SourceRange::new(Micros(0), Micros(1_000_000));
        assert_eq!(
            gain_filters(&[(range, -50)]),
            "volume=volume=-0.50dB:enable='between(t,0.000000,1.000000)'"
        );
    }

    fn stream(width: u32, height: u32, tags: [Option<&str>; 4]) -> ae_core::media::VideoStream {
        let [space, range, primaries, transfer] = tags.map(|tag| tag.map(str::to_owned));
        ae_core::media::VideoStream {
            index: 0,
            codec: "h264".into(),
            width,
            height,
            pix_fmt: Some("yuv420p".into()),
            frame_rate: Rational::new(30, 1).ok(),
            avg_frame_rate: Rational::new(30, 1).ok(),
            color_transfer: transfer,
            color_primaries: primaries,
            color_space: space,
            color_range: range,
            rotation: 0,
            dolby_vision: false,
            duration: Some(Micros(3_000_000)),
        }
    }

    /// The four HD sources of S18-A3: unmarked, BT.709, BT.601 and HDR.
    fn hd_sources() -> Vec<(&'static str, ae_core::media::VideoStream)> {
        vec![
            ("sem marca", stream(1920, 1080, [None; 4])),
            (
                "bt709",
                stream(
                    1920,
                    1080,
                    [Some("bt709"), Some("tv"), Some("bt709"), Some("bt709")],
                ),
            ),
            (
                "bt601",
                stream(
                    1920,
                    1080,
                    [
                        Some("smpte170m"),
                        Some("tv"),
                        Some("smpte170m"),
                        Some("smpte170m"),
                    ],
                ),
            ),
            (
                "hdr",
                stream(
                    3840,
                    2160,
                    [
                        Some("bt2020nc"),
                        Some("tv"),
                        Some("bt2020"),
                        Some("smpte2084"),
                    ],
                ),
            ),
        ]
    }

    /// The graph of an export without edits of an HD source of 30 fps
    /// before Sprint 18 (b3f1318), text by text: the "before" of S18-A3.
    fn graph_before(hdr: bool, preset: ExportPreset) -> String {
        let size = match preset {
            ExportPreset::Original | ExportPreset::Uhd4k if hdr => "scale=3840:2160:flags=bicubic",
            ExportPreset::Original | ExportPreset::Full1080 | ExportPreset::Uhd4k => {
                "scale=1920:1080:flags=bicubic"
            }
            ExportPreset::Vertical => {
                "scale=1080:1920:force_original_aspect_ratio=increase:flags=bicubic,crop=1080:1920"
            }
            ExportPreset::QuickTest => "scale=960:540:flags=bicubic",
        };
        let tone = if hdr {
            ",zscale=t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,\
             tonemap=tonemap=mobius:param=0.7:desat=0,zscale=t=bt709:m=bt709:r=tv"
        } else {
            ""
        };
        format!("{size}{tone},fps=30/1,format=yuv420p,setsar=1")
    }

    /// S18-A3 (ADR 0032, item 7 and its S18-T04 note): without layers, the
    /// graph of an HD source is the one of before, then one `setparams`
    /// with the marks of the source; no step marks a base.
    #[test]
    fn an_hd_export_without_layers_only_gains_the_final_marks() {
        let encoders: [H264Encoder; 0] = [];
        for (name, video) in hd_sources() {
            let info = ae_core::media::MediaInfo {
                container: "mov,mp4,m4a,3gp,3g2,mj2".into(),
                duration: Micros(3_000_000),
                start_time: Micros(0),
                size_bytes: 1,
                video: Some(video.clone()),
                audio: Vec::new(),
            };
            let flags = info.stream_flags();
            let hdr = flags.hdr.is_some();
            assert_eq!(hdr, name == "hdr");
            for preset in ExportPreset::ALL {
                let request = ExportRequest {
                    ffmpeg: Path::new("ffmpeg"),
                    ffprobe: Path::new("ffprobe"),
                    input: Path::new("fonte.mp4"),
                    output: Path::new("saida.mp4"),
                    info: &info,
                    flags: &flags,
                    voice_track: 0,
                    encoders: &encoders,
                    settings: ExportSettings {
                        preset,
                        frame_rate: None,
                        quality: None,
                    },
                };
                let before = plan(&request).expect("a plan");
                assert_eq!(
                    before.filter,
                    graph_before(hdr, preset),
                    "{name}, {preset:?}"
                );
                let after = described_plan(&request).expect("a plan");
                // Every preset keeps 720 lines or more, except the quick
                // test, whose 540 lines change the reading of an unmarked
                // source (item 6).
                let marks = if name == "sem marca" && preset == ExportPreset::QuickTest {
                    "setparams=range=tv:colorspace=bt709:color_primaries=unknown:\
                     color_trc=unknown"
                        .to_owned()
                } else {
                    segment_marks(&video, hdr)
                };
                assert_eq!(
                    after.filter,
                    format!("{},{marks}", before.filter),
                    "{name}, {preset:?}"
                );
                assert_eq!((after.width, after.height), (before.width, before.height));
            }
            assert_eq!(marked_base(&video, hdr, false), None, "{name}");
            assert!(marked_base(&video, hdr, true).is_some(), "{name}");
        }
    }

    /// ADR 0032, item 6: an unmarked source whose output height changes the
    /// reading gets the matrix of its pixels at the limited range; a marked
    /// one keeps its own description.
    #[test]
    fn the_output_says_its_matrix_when_its_height_would_change_the_reading() {
        let unmarked_hd = stream(1920, 1080, [None; 4]);
        assert_eq!(
            output_marks(&unmarked_hd, false, 540),
            "setparams=range=tv:colorspace=bt709:color_primaries=unknown:color_trc=unknown"
        );
        assert_eq!(
            output_marks(&unmarked_hd, false, 1080),
            segment_marks(&unmarked_hd, false)
        );
        let unmarked_sd = stream(640, 480, [None; 4]);
        assert_eq!(
            output_marks(&unmarked_sd, false, 1080),
            "setparams=range=tv:colorspace=smpte170m:color_primaries=unknown:color_trc=unknown"
        );
        assert_eq!(
            output_marks(&unmarked_sd, false, 480),
            segment_marks(&unmarked_sd, false)
        );
        // A full-range source without a matrix keeps its range.
        let full = stream(1920, 1080, [None, Some("pc"), None, None]);
        assert_eq!(
            output_marks(&full, false, 540),
            "setparams=range=pc:colorspace=bt709:color_primaries=unknown:color_trc=unknown"
        );
        let marked = stream(
            1920,
            1080,
            [
                Some("smpte170m"),
                Some("tv"),
                Some("smpte170m"),
                Some("smpte170m"),
            ],
        );
        assert_eq!(
            output_marks(&marked, false, 540),
            segment_marks(&marked, false)
        );
    }
}
