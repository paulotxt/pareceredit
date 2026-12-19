//! Commands for the picture of one video: its format, the fixed framings,
//! the emphasis zooms and the colour (docs/adr/0020-decisoes-da-sprint-9.md).
//!
//! The view carries what the preview needs to show the same frame as the
//! export: the window of each frame where it changes, from the same
//! function as the export (`ae_export::frame_plan` and
//! `ae_frame::final_window`), and the colour table as a binary file served
//! by the `stream` protocol.

use std::path::Path;

use ae_core::ops::OpId;
use ae_core::project::MediaAsset;
use ae_core::time::{Micros, Rational};
use ae_export::{frame_plan, ExportPreset, ExportSettings};
use ae_frame::colour::{self, ColourParams};
use ae_frame::reframe::{self as reframing};
use ae_frame::zoom::{self as zooming};
use ae_frame::{
    final_window, Aspect, Centre, FollowMode, FrameError, ZoomCentre, ZoomParams, ZoomStyle,
};
use ae_store::ProjectStore;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::captions::{asset_of, output_format};
use crate::dto::{CommandError, ErrorCode};
use crate::state::AppState;
use crate::stream::{url_for, MediaRegistry};

impl From<FrameError> for CommandError {
    fn from(error: FrameError) -> Self {
        let detail = error.to_string();
        match error {
            FrameError::Store(error) => error.into(),
            FrameError::Invalid(_) | FrameError::Cube { .. } => {
                Self::new(ErrorCode::InvalidValue, detail)
            }
            FrameError::Overlap => Self::new(ErrorCode::HoldOverlap, detail),
            FrameError::NotAHold => Self::new(ErrorCode::UnknownHold, detail),
            FrameError::Corrupt(_) => Self::new(ErrorCode::Corrupt, detail),
            FrameError::FacesUnavailable => Self::new(ErrorCode::ModelMissing, detail),
            FrameError::LutMissing(_) => Self::new(ErrorCode::MissingLut, detail),
            FrameError::Io { .. } => Self::new(ErrorCode::Io, detail),
        }
    }
}

/// The format of a video: `aspect` is "9:16", "1:1" or "4:5".
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FormatView {
    pub aspect: String,
    /// "center" (the only one until the face model exists, B8) or "face".
    pub mode: String,
}

/// A stretch of the source where the window stays on a point. Times in
/// source milliseconds, the point in fractions of the frame.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HoldView {
    pub id: u32,
    pub start_ms: u32,
    pub end_ms: u32,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ZoomView {
    pub id: u32,
    pub word_id: u32,
    pub word: String,
    /// The word, in source milliseconds.
    pub start_ms: u32,
    pub end_ms: u32,
    pub scale: f32,
    /// "smooth" or "punch".
    pub style: String,
    /// A fixed point of the window, as fractions; none follows the target.
    pub point: Option<[f32; 2]>,
    /// Made by "Zoom nas palavras marcadas".
    pub auto: bool,
    /// The word is cut: the zoom is kept but leaves the output.
    pub cut: bool,
    /// How much the picture is enlarged at its peak, when that passes the
    /// resolution available (ADR 0020, item 15).
    pub upscale: Option<f32>,
}

/// The window of the frames from `at_us` of the source on, as fractions of
/// the frame as shown, until the next key.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WindowKey {
    pub at_us: f64,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// The colour of a video as the panel shows it.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ColourView {
    pub lut: Option<LutView>,
    pub intensity: f32,
    pub exposure: f32,
    pub contrast: f32,
    pub saturation: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LutView {
    pub sha256: String,
    pub title: String,
    pub size: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FrameView {
    pub source_width: u32,
    pub source_height: u32,
    /// The source is HDR (HLG or PQ): the export, and the proxy the
    /// preview shows, are SDR BT.709 (ADR 0020, item 20).
    pub hdr: bool,
    pub format: Option<FormatView>,
    /// Whether "follow the face" can be offered: never until the face
    /// model exists (B8, ADR 0020 item 4).
    pub faces_available: bool,
    /// The format the export applies with the chosen preset: the Vertical
    /// preset gives 9:16 even to a video without a format.
    pub effective_aspect: Option<String>,
    pub output_width: u32,
    pub output_height: u32,
    /// The reframing window enlarges the picture by this factor.
    pub format_upscale: Option<f32>,
    pub holds: Vec<HoldView>,
    pub zooms: Vec<ZoomView>,
    /// Empty when every frame shows the whole picture.
    pub windows: Vec<WindowKey>,
    pub colour: Option<ColourView>,
    /// The colour table for the preview (`GRID_SIZE`³ RGB points of
    /// little-endian 32-bit floats, red fastest); none when the colour
    /// changes nothing or its LUT is missing.
    pub colour_table_url: Option<String>,
    pub colour_table_size: u32,
    /// The title of the LUT the colour uses when it is no longer in the
    /// LUT folder: the colour cannot be shown or exported until it is
    /// imported again (ADR 0020, item 18).
    pub missing_lut: Option<String>,
}

fn aspect_of(text: &str) -> Result<Aspect, CommandError> {
    Aspect::ALL
        .into_iter()
        .find(|aspect| aspect.label() == text)
        .ok_or_else(|| CommandError::new(ErrorCode::InvalidValue, format!("format \"{text}\"")))
}

fn mode_name(mode: FollowMode) -> &'static str {
    match mode {
        FollowMode::Center => "center",
        FollowMode::Face => "face",
    }
}

fn ms(time: Micros) -> u32 {
    u32::try_from(time.0.max(0) / 1000).unwrap_or(u32::MAX)
}

fn us(ms: u32) -> Micros {
    Micros(i64::from(ms) * 1000)
}

fn op_id(id: OpId) -> u32 {
    u32::try_from(id.0).unwrap_or(u32::MAX)
}

/// The keys of the window of each frame of the source at `rate`: one at
/// the first frame and one at each frame where the window changes.
fn window_keys(
    plan: &ae_export::FramePlan,
    follow: &dyn Fn(Micros) -> Centre,
    duration: Micros,
    rate: Rational,
) -> Vec<WindowKey> {
    if plan.reframe.is_none() && plan.zooms.is_empty() {
        return Vec::new();
    }
    let (num, den) = (i128::from(rate.num()), i128::from(rate.den()));
    let (sw, sh) = (f64::from(plan.source.width), f64::from(plan.source.height));
    let mut keys: Vec<WindowKey> = Vec::new();
    let mut frame: i128 = 0;
    loop {
        let at = i64::try_from(frame * 1_000_000 * den / num).unwrap_or(i64::MAX);
        if at >= duration.0 {
            break;
        }
        let rect = final_window(
            plan.reframe.as_ref(),
            &plan.zooms,
            plan.source,
            follow,
            Micros(at),
        );
        let key = WindowKey {
            at_us: at as f64,
            x: (rect.x / sw) as f32,
            y: (rect.y / sh) as f32,
            width: (rect.width / sw) as f32,
            height: (rect.height / sh) as f32,
        };
        let same = keys.last().is_some_and(|last| {
            (last.x, last.y, last.width, last.height) == (key.x, key.y, key.width, key.height)
        });
        if !same {
            keys.push(key);
        }
        frame += 1;
    }
    keys
}

fn colour_view(params: &ColourParams) -> ColourView {
    ColourView {
        lut: params.lut.as_ref().map(|lut| LutView {
            sha256: lut.sha256.clone(),
            title: lut.title.clone(),
            size: lut.size,
        }),
        intensity: params.intensity as f32,
        exposure: params.exposure as f32,
        contrast: params.contrast as f32,
        saturation: params.saturation as f32,
    }
}

pub(crate) fn view(
    app: &AppHandle,
    store: &ProjectStore,
    asset: &MediaAsset,
    preset: ExportPreset,
) -> Result<FrameView, CommandError> {
    let state = app.state::<AppState>();
    let operations = store.operations(Some(asset.id))?;
    let words = store.words(asset.id)?;
    let reframe = reframing::read(&operations)?;
    let zooms = zooming::zooms(&operations)?;
    let cuts = ae_cuts::accepted_cuts(&operations, asset.probe.duration);
    let settings = ExportSettings {
        preset,
        ..ExportSettings::default()
    };
    let plan = frame_plan(
        &settings,
        &asset.probe,
        &asset.flags,
        reframe.as_ref(),
        &zooms,
        &cuts,
    )
    .map_err(|error| CommandError::new(ErrorCode::InvalidMedia, error.to_string()))?;
    // Outside the holds the window stays in the middle, as in the export:
    // following the face needs the model (B8).
    let (sw, sh) = (plan.source.width, plan.source.height);
    let middle = move |_: Micros| Centre {
        x: f64::from(sw) / 2.0,
        y: f64::from(sh) / 2.0,
    };
    let (_, _, rate) = output_format(asset)?;
    let windows = window_keys(&plan, &middle, asset.probe.duration, Rational::from(rate));
    let warning_of = |id: OpId| {
        plan.upscale
            .zooms
            .iter()
            .find(|warning| warning.ids.contains(&id))
            .map(|warning| warning.factor as f32)
    };
    let in_output = |id: OpId| plan.zooms.spans.iter().any(|span| span.ids.contains(&id));
    let auto_ids: Vec<OpId> = operations
        .iter()
        .filter(|op| matches!(op.origin, ae_core::ops::Origin::Auto { .. }))
        .map(|op| op.id)
        .collect();
    let zoom_views = zooms
        .iter()
        .map(|zoom| ZoomView {
            id: op_id(zoom.id),
            word_id: u32::try_from(zoom.word_id).unwrap_or(u32::MAX),
            word: words
                .iter()
                .find(|word| word.id.0 == zoom.word_id)
                .map(|word| word.text.clone())
                .unwrap_or_default(),
            start_ms: ms(zoom.start),
            end_ms: ms(zoom.end),
            scale: zoom.params.scale as f32,
            style: match zoom.params.style {
                ZoomStyle::Smooth => "smooth",
                ZoomStyle::Punch => "punch",
            }
            .to_owned(),
            point: match zoom.params.centre {
                ZoomCentre::Target => None,
                ZoomCentre::Point { x, y } => Some([x as f32, y as f32]),
            },
            auto: auto_ids.contains(&zoom.id),
            cut: !in_output(zoom.id),
            upscale: warning_of(zoom.id),
        })
        .collect();
    let params = colour::read_colour(&operations)?;
    let (table, missing_lut) = match params.as_ref().filter(|params| !params.is_neutral()) {
        None => (None, None),
        Some(params) => {
            let lut = match &params.lut {
                Some(lut) => match colour::load_lut(&state.paths.luts(), lut) {
                    Ok(cube) => Ok(Some(cube)),
                    Err(FrameError::LutMissing(title)) => Err(title),
                    Err(error) => return Err(error.into()),
                },
                None => Ok(None),
            };
            match lut {
                Ok(lut) => {
                    let file = colour::grid_binary_file(
                        &state.paths.cache.join("colour"),
                        params,
                        lut.as_ref(),
                    )?;
                    let id = format!("colour-{}", asset.id.0);
                    app.state::<MediaRegistry>().register(&id, file);
                    // The file name changes with the parameters, so the
                    // webview never keeps an old table from its cache.
                    let version = store.revision()?;
                    (Some(format!("{}?v={version}", url_for(&id))), None)
                }
                Err(message) => (None, Some(message)),
            }
        }
    };
    Ok(FrameView {
        source_width: sw,
        source_height: sh,
        hdr: asset.flags.hdr.is_some(),
        format: reframe.as_ref().map(|reframe| FormatView {
            aspect: reframe.aspect.label().to_owned(),
            mode: mode_name(reframe.mode).to_owned(),
        }),
        faces_available: false,
        effective_aspect: plan
            .reframe
            .as_ref()
            .map(|reframe| reframe.aspect.label().to_owned()),
        output_width: plan.output.0,
        output_height: plan.output.1,
        format_upscale: plan.upscale.format.map(|factor| factor as f32),
        holds: reframe
            .as_ref()
            .map(|reframe| {
                reframe
                    .holds
                    .iter()
                    .map(|hold| HoldView {
                        id: op_id(hold.id),
                        start_ms: ms(hold.start),
                        end_ms: ms(hold.end),
                        x: hold.x as f32,
                        y: hold.y as f32,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        zooms: zoom_views,
        windows,
        colour: params.as_ref().map(colour_view),
        colour_table_url: table,
        colour_table_size: u32::try_from(colour::GRID_SIZE).unwrap_or(u32::MAX),
        missing_lut,
    })
}

pub(crate) fn preset_of(text: &str) -> Result<ExportPreset, CommandError> {
    ExportPreset::parse(text)
        .ok_or_else(|| CommandError::new(ErrorCode::InvalidValue, format!("preset \"{text}\"")))
}

/// Runs `action` on the open project, on the blocking pool, and returns the
/// picture of `asset_id` as it is afterwards, for the export `preset`.
async fn frame_edit(
    app: AppHandle,
    asset_id: u32,
    preset: String,
    action: impl FnOnce(&AppHandle, &mut ProjectStore, &MediaAsset) -> Result<(), CommandError>
        + Send
        + 'static,
) -> Result<FrameView, CommandError> {
    let preset = preset_of(&preset)?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut guard = state.project();
        let open = guard
            .as_mut()
            .ok_or_else(|| CommandError::new(ErrorCode::NoProject, "no project is open"))?;
        let asset = asset_of(&open.store, asset_id)?;
        action(&app, &mut open.store, &asset)?;
        view(&app, &open.store, &asset, preset)
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

#[tauri::command]
pub async fn frame_view(
    app: AppHandle,
    asset_id: u32,
    preset: String,
) -> Result<FrameView, CommandError> {
    frame_edit(app, asset_id, preset, |_, _, _| Ok(())).await
}

/// Sets the format of the video, or takes it away with `None`.
#[tauri::command]
pub async fn set_frame_format(
    app: AppHandle,
    asset_id: u32,
    preset: String,
    format: Option<FormatView>,
) -> Result<FrameView, CommandError> {
    let format = match format {
        Some(format) => {
            let mode = match format.mode.as_str() {
                "center" => FollowMode::Center,
                "face" => FollowMode::Face,
                other => {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        format!("mode \"{other}\""),
                    ))
                }
            };
            Some((aspect_of(&format.aspect)?, mode))
        }
        None => None,
    };
    frame_edit(app, asset_id, preset, move |_, store, asset| {
        // No build has the face model yet (B8).
        reframing::set_format(store, asset, format, false)?;
        Ok(())
    })
    .await
}

/// Keeps the window on the point `x`, `y` (fractions of the frame) over
/// `start_ms..end_ms` of the source.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn add_frame_hold(
    app: AppHandle,
    asset_id: u32,
    preset: String,
    start_ms: u32,
    end_ms: u32,
    x: f32,
    y: f32,
) -> Result<FrameView, CommandError> {
    frame_edit(app, asset_id, preset, move |_, store, asset| {
        reframing::add_hold(
            store,
            asset,
            us(start_ms),
            us(end_ms),
            f64::from(x),
            f64::from(y),
        )?;
        Ok(())
    })
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn set_frame_hold(
    app: AppHandle,
    asset_id: u32,
    preset: String,
    hold_id: u32,
    start_ms: u32,
    end_ms: u32,
    x: f32,
    y: f32,
) -> Result<FrameView, CommandError> {
    frame_edit(app, asset_id, preset, move |_, store, asset| {
        reframing::set_hold(
            store,
            asset,
            OpId(i64::from(hold_id)),
            us(start_ms),
            us(end_ms),
            f64::from(x),
            f64::from(y),
        )?;
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn delete_frame_hold(
    app: AppHandle,
    asset_id: u32,
    preset: String,
    hold_id: u32,
) -> Result<FrameView, CommandError> {
    frame_edit(app, asset_id, preset, move |_, store, asset| {
        reframing::delete_hold(store, asset, OpId(i64::from(hold_id)))?;
        Ok(())
    })
    .await
}

/// A zoom as the panel sends it.
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ZoomInput {
    pub scale: f32,
    pub style: String,
    pub point: Option<[f32; 2]>,
}

fn zoom_params(input: &ZoomInput) -> Result<ZoomParams, CommandError> {
    let style = match input.style.as_str() {
        "smooth" => ZoomStyle::Smooth,
        "punch" => ZoomStyle::Punch,
        other => {
            return Err(CommandError::new(
                ErrorCode::InvalidValue,
                format!("zoom style \"{other}\""),
            ))
        }
    };
    let params = ZoomParams {
        // Kept to the hundredth: f32 to f64 would turn 1.25 into 1.25 but
        // 1.12 into 1.1200000047…
        scale: (f64::from(input.scale) * 100.0).round() / 100.0,
        style,
        centre: match input.point {
            None => ZoomCentre::Target,
            Some([x, y]) => ZoomCentre::Point {
                x: f64::from(x),
                y: f64::from(y),
            },
        },
    };
    Ok(params)
}

#[tauri::command]
pub async fn add_word_zoom(
    app: AppHandle,
    asset_id: u32,
    preset: String,
    word_id: u32,
    zoom: ZoomInput,
) -> Result<FrameView, CommandError> {
    let params = zoom_params(&zoom)?;
    frame_edit(app, asset_id, preset, move |_, store, asset| {
        zooming::add_zoom(store, asset, i64::from(word_id), params)?;
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn set_word_zoom(
    app: AppHandle,
    asset_id: u32,
    preset: String,
    zoom_id: u32,
    zoom: ZoomInput,
) -> Result<FrameView, CommandError> {
    let params = zoom_params(&zoom)?;
    frame_edit(app, asset_id, preset, move |_, store, asset| {
        zooming::set_zoom(store, asset, OpId(i64::from(zoom_id)), params)?;
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn delete_word_zoom(
    app: AppHandle,
    asset_id: u32,
    preset: String,
    zoom_id: u32,
) -> Result<FrameView, CommandError> {
    frame_edit(app, asset_id, preset, move |_, store, asset| {
        zooming::delete_zoom(store, asset, OpId(i64::from(zoom_id)))?;
        Ok(())
    })
    .await
}

/// "Zoom nas palavras marcadas": a zoom on each accepted emphasis mark.
#[tauri::command]
pub async fn zoom_marked_words(
    app: AppHandle,
    asset_id: u32,
    preset: String,
) -> Result<FrameView, CommandError> {
    frame_edit(app, asset_id, preset, move |_, store, asset| {
        zooming::zoom_marked_words(store, asset)?;
        Ok(())
    })
    .await
}

/// Sets the colour of the video, or takes it away with `None`.
#[tauri::command]
pub async fn set_colour(
    app: AppHandle,
    asset_id: u32,
    preset: String,
    colour: Option<ColourView>,
) -> Result<FrameView, CommandError> {
    let params = colour.map(|colour| ColourParams {
        lut: colour.lut.map(|lut| colour::LutRef {
            sha256: lut.sha256,
            title: lut.title,
            size: lut.size,
        }),
        // Kept to the hundredth, like the sliders.
        intensity: hundredth(colour.intensity),
        exposure: hundredth(colour.exposure),
        contrast: hundredth(colour.contrast),
        saturation: hundredth(colour.saturation),
    });
    frame_edit(app, asset_id, preset, move |_, store, asset| {
        colour::set_colour(store, asset, params)?;
        Ok(())
    })
    .await
}

fn hundredth(value: f32) -> f64 {
    (f64::from(value) * 100.0).round() / 100.0
}

/// Copies a `.cube` file into the LUT folder (the original is only read)
/// and returns how the colour names it.
#[tauri::command]
pub async fn import_lut(app: AppHandle, path: String) -> Result<LutView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let folder = app.state::<AppState>().paths.luts();
        std::fs::create_dir_all(&folder)
            .map_err(|error| CommandError::new(ErrorCode::Io, error.to_string()))?;
        let lut = colour::import_lut(Path::new(&path), &folder)?;
        Ok(LutView {
            sha256: lut.sha256,
            title: lut.title,
            size: lut.size,
        })
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framing_and_lut_errors_have_their_own_codes() {
        let code = |error: FrameError| CommandError::from(error).code;
        assert_eq!(code(FrameError::Overlap), ErrorCode::HoldOverlap);
        assert_eq!(code(FrameError::NotAHold), ErrorCode::UnknownHold);
        assert_eq!(
            code(FrameError::LutMissing("Quente".into())),
            ErrorCode::MissingLut
        );
        assert_eq!(code(FrameError::Invalid("x")), ErrorCode::InvalidValue);
        assert_eq!(code(FrameError::FacesUnavailable), ErrorCode::ModelMissing);
    }

    #[test]
    fn a_zoom_scale_keeps_its_hundredth() {
        let params = zoom_params(&ZoomInput {
            scale: 1.12,
            style: "smooth".into(),
            point: None,
        })
        .unwrap_or_else(|error| panic!("{error:?}"));
        assert_eq!(params.scale, 1.12);
        assert!(zoom_params(&ZoomInput {
            scale: 1.5,
            style: "spin".into(),
            point: None,
        })
        .is_err());
    }

    fn plan(reframe: Option<ae_frame::Reframe>) -> ae_export::FramePlan {
        let source = ae_frame::Size::new(1920, 1080);
        ae_export::FramePlan {
            reframe,
            zooms: ae_frame::ZoomTrack::default(),
            source,
            window: ae_frame::window_size(source, Aspect::Vertical),
            output: (1080, 1920),
            upscale: ae_export::UpscaleReport::default(),
        }
    }

    #[test]
    fn the_window_keys_change_only_where_the_window_moves() {
        let middle = |_: Micros| Centre { x: 960.0, y: 540.0 };
        let rate = Rational::new(30, 1).unwrap_or_else(|error| panic!("{error:?}"));
        // Without a format nor zooms every frame shows the whole picture.
        assert!(window_keys(&plan(None), &middle, Micros(10_000_000), rate).is_empty());
        let reframe = ae_frame::Reframe {
            aspect: Aspect::Vertical,
            mode: FollowMode::Center,
            holds: vec![ae_frame::Hold {
                id: OpId(7),
                start: Micros(2_000_000),
                end: Micros(4_000_000),
                x: 0.2,
                y: 0.5,
            }],
        };
        let keys = window_keys(&plan(Some(reframe)), &middle, Micros(10_000_000), rate);
        let first = keys[0];
        assert_eq!(first.at_us, 0.0);
        assert!((first.x - (1920.0 - 608.0) / 2.0 / 1920.0).abs() < 1e-6);
        assert!((first.width - 608.0 / 1920.0).abs() < 1e-6);
        assert_eq!(first.height, 1.0);
        // The window at 3 s, inside the hold: centred on 20 % of the frame.
        let at = |time: f64| {
            *keys
                .iter()
                .rev()
                .find(|key| key.at_us <= time)
                .unwrap_or(&first)
        };
        let held = at(3_000_000.0);
        assert!((held.x + held.width / 2.0 - 0.2).abs() < 1e-3, "{held:?}");
        // Back in the middle after the hold, and only the ramps add keys:
        // two of 300 ms at 30 frames per second, far from 300 frames.
        assert!((at(5_000_000.0).x - first.x).abs() < 1e-6);
        assert!(keys.len() <= 1 + 2 * 10, "{} keys", keys.len());
    }

    #[test]
    fn formats_are_read_by_their_label() {
        assert!(matches!(aspect_of("9:16"), Ok(Aspect::Vertical)));
        assert!(matches!(aspect_of("4:5"), Ok(Aspect::Portrait)));
        assert!(aspect_of("16:9").is_err());
    }
}
