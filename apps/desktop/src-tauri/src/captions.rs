//! Commands for the subtitles of one media file: the template, the blocks
//! and the fonts, and what the preview needs to draw them
//! (docs/adr/0014-decisoes-da-sprint-4.md).

use ae_captions::{BlockEdit, Captions, CaptionsError, FontsError, ImportedFont};
use ae_core::ops::OpId;
use ae_core::project::MediaAsset;
use ae_core::time::FrameRate;
use ae_store::ProjectStore;
use ae_subtitles::fonts::{Embedding, FontFace};
use ae_subtitles::template::Style;
use ae_subtitles::Template;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::dto::{CommandError, ErrorCode};
use crate::state::AppState;
use crate::stream::{url_for, MediaRegistry};

impl From<CaptionsError> for CommandError {
    fn from(error: CaptionsError) -> Self {
        let detail = error.to_string();
        match error {
            CaptionsError::Store(error) => error.into(),
            CaptionsError::Template(_) | CaptionsError::Stored { .. } => {
                Self::new(ErrorCode::InvalidTemplate, detail)
            }
            CaptionsError::UnknownWord(_)
            | CaptionsError::EmptyBlock
            | CaptionsError::SharedWord(_)
            | CaptionsError::UnknownBlock(_) => Self::new(ErrorCode::Conflict, detail),
        }
    }
}

impl From<FontsError> for CommandError {
    fn from(error: FontsError) -> Self {
        let detail = error.to_string();
        match error {
            FontsError::Extension(_) | FontsError::Invalid { .. } => {
                Self::new(ErrorCode::InvalidFont, detail)
            }
            FontsError::Io { .. } => Self::new(ErrorCode::Io, detail),
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CaptionWordView {
    pub id: u32,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CaptionBlockView {
    /// Stable while the first word stays: the id of that word.
    pub key: u32,
    /// The operation of a block the user edited; absent for derived ones.
    pub pinned: Option<u32>,
    /// Output time.
    pub start_ms: u32,
    pub end_ms: u32,
    pub lines: Vec<Vec<CaptionWordView>>,
    /// The block's own style, as JSON, when it has one.
    pub style: Option<String>,
    /// Deleted from the timeline: not drawn, brought back by undo or unpin.
    pub hidden: bool,
}

/// Frames `[start, end)` of the source kept in the output, at the rate of
/// the export: how the preview turns the time of a frame into output time.
#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FrameSpanView {
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CaptionsView {
    pub asset_id: u32,
    pub revision: u32,
    /// The template as JSON; absent when the subtitles are off.
    pub template: Option<String>,
    pub blocks: Vec<CaptionBlockView>,
    /// What the subtitle engine draws, as JSON (times in output
    /// microseconds); absent when the subtitles are off.
    pub scene: Option<String>,
    /// Size of the exported picture: the preview draws at this size.
    pub width: u32,
    pub height: u32,
    /// Frame rate of the export, as numerator and denominator.
    pub frame_rate: (u32, u32),
    pub kept_frames: Vec<FrameSpanView>,
}

fn json(value: &impl Serialize) -> Result<String, CommandError> {
    serde_json::to_string(value)
        .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))
}

fn word_id(id: i64) -> u32 {
    u32::try_from(id).unwrap_or(u32::MAX)
}

pub(crate) fn asset_of(store: &ProjectStore, asset_id: u32) -> Result<MediaAsset, CommandError> {
    store
        .assets()?
        .into_iter()
        .find(|asset| asset.id.0 == i64::from(asset_id))
        .ok_or_else(|| CommandError::new(ErrorCode::UnknownAsset, asset_id.to_string()))
}

/// Size and frame rate of the export of `asset`.
pub(crate) fn output_format(asset: &MediaAsset) -> Result<(u32, u32, FrameRate), CommandError> {
    let plan = ae_media::plan_transcode(&asset.probe, &asset.flags, u32::MAX)
        .ok_or_else(|| CommandError::new(ErrorCode::Internal, "the media has no picture"))?;
    let rate = FrameRate::try_from(plan.frame_rate)
        .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?;
    Ok((plan.width, plan.height, rate))
}

/// The size the subtitles of `asset` are laid out at, and the rate of its
/// export: the size of the Original preset, reframed when the video is.
pub(crate) fn caption_plan(
    store: &ProjectStore,
    asset: &MediaAsset,
) -> Result<(u32, u32, FrameRate), CommandError> {
    Ok(
        if ae_media::plan_transcode(&asset.probe, &asset.flags, u32::MAX).is_some() {
            let (width, height, rate) = output_format(asset)?;
            // The export burns the subtitles on the reframed picture: the
            // preview lays them out at its proportions (ADR 0020, item 11),
            // at the size the Original preset gives.
            let operations = store.operations(Some(asset.id))?;
            match ae_frame::reframe::read(&operations)? {
                Some(reframe) => {
                    let window =
                        ae_frame::window_size(ae_frame::Size::new(width, height), reframe.aspect);
                    let (width, height) = ae_export::ExportPreset::Original
                        .reframed_size(reframe.aspect, (window.width, window.height));
                    (width, height, rate)
                }
                None => (width, height, rate),
            }
        } else {
            // Sound only: no picture to put subtitles on.
            (
                0,
                0,
                FrameRate::new(30, 1)
                    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?,
            )
        },
    )
}

fn view(store: &ProjectStore, asset: &MediaAsset) -> Result<CaptionsView, CommandError> {
    let captions: Option<Captions> = ae_captions::captions(store, asset)?;
    let (map, _) = ae_cuts::edits(store, asset)?;
    let (width, height, rate) = caption_plan(store, asset)?;
    let ratio = rate.as_rational();
    let words: std::collections::HashMap<i64, String> = store
        .words(asset.id)?
        .into_iter()
        .map(|word| (word.id.0, word.text))
        .collect();
    let blocks = match &captions {
        Some(captions) => captions
            .blocks
            .iter()
            .map(|block| {
                Ok(CaptionBlockView {
                    key: word_id(block.key),
                    pinned: block.pinned.map(|op| word_id(op.0)),
                    start_ms: u32::try_from(block.caption.start_us / 1000).unwrap_or(u32::MAX),
                    end_ms: u32::try_from(block.caption.end_us / 1000).unwrap_or(u32::MAX),
                    lines: block
                        .lines
                        .iter()
                        .map(|line| {
                            line.iter()
                                .map(|id| CaptionWordView {
                                    id: word_id(*id),
                                    text: words.get(id).cloned().unwrap_or_default(),
                                })
                                .collect()
                        })
                        .collect(),
                    style: block.caption.style.as_ref().map(json).transpose()?,
                    hidden: block.hidden,
                })
            })
            .collect::<Result<Vec<_>, CommandError>>()?,
        None => Vec::new(),
    };
    Ok(CaptionsView {
        asset_id: word_id(asset.id.0),
        revision: u32::try_from(store.revision()?).unwrap_or(u32::MAX),
        template: captions.as_ref().map(|c| json(&c.template)).transpose()?,
        blocks,
        scene: captions.as_ref().map(|c| json(&c.scene())).transpose()?,
        width,
        height,
        frame_rate: (
            u32::try_from(ratio.num()).unwrap_or(30),
            u32::try_from(ratio.den()).unwrap_or(1),
        ),
        kept_frames: map
            .kept_frames(rate)
            .into_iter()
            .map(|span| FrameSpanView {
                start: u32::try_from(span.start).unwrap_or(u32::MAX),
                end: u32::try_from(span.end).unwrap_or(u32::MAX),
            })
            .collect(),
    })
}

/// Runs `action` on the open project, on the blocking pool, and returns the
/// subtitles of `asset_id` as they are afterwards.
async fn captions_edit(
    app: AppHandle,
    asset_id: u32,
    action: impl FnOnce(&mut ProjectStore, &MediaAsset) -> Result<(), CommandError> + Send + 'static,
) -> Result<CaptionsView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut guard = state.project();
        let open = guard
            .as_mut()
            .ok_or_else(|| CommandError::new(ErrorCode::NoProject, "no project is open"))?;
        let asset = asset_of(&open.store, asset_id)?;
        action(&mut open.store, &asset)?;
        view(&open.store, &asset)
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// The subtitles of one asset.
#[tauri::command]
pub async fn captions_view(app: AppHandle, asset_id: u32) -> Result<CaptionsView, CommandError> {
    captions_edit(app, asset_id, |_, _| Ok(())).await
}

/// Turns the subtitles on with `template` (JSON), or changes the template.
#[tauri::command]
pub async fn set_caption_template(
    app: AppHandle,
    asset_id: u32,
    template: String,
) -> Result<CaptionsView, CommandError> {
    captions_edit(app, asset_id, move |store, asset| {
        let template = Template::from_json(&template)
            .map_err(|error| CommandError::new(ErrorCode::InvalidTemplate, error.to_string()))?;
        ae_captions::set_template(store, asset, template)?;
        Ok(())
    })
    .await
}

/// Turns the subtitles off. The edited blocks are kept.
#[tauri::command]
pub async fn disable_captions(app: AppHandle, asset_id: u32) -> Result<CaptionsView, CommandError> {
    captions_edit(app, asset_id, |store, asset| {
        ae_captions::disable(store, asset)?;
        Ok(())
    })
    .await
}

/// A block as the user wants it.
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BlockEditView {
    /// Word ids, line by line.
    pub lines: Vec<Vec<u32>>,
    /// The block's own style, as JSON.
    pub style: Option<String>,
    /// Deleted from the timeline: kept but not drawn. False when absent.
    #[serde(default)]
    pub hidden: bool,
}

/// Pins the given blocks as they are, replacing the edited blocks that
/// share words with them: one undoable step.
#[tauri::command]
pub async fn edit_caption_blocks(
    app: AppHandle,
    asset_id: u32,
    blocks: Vec<BlockEditView>,
) -> Result<CaptionsView, CommandError> {
    captions_edit(app, asset_id, move |store, asset| {
        let edits = blocks
            .into_iter()
            .map(|block| {
                let style = block
                    .style
                    .map(|json| serde_json::from_str::<Style>(&json))
                    .transpose()
                    .map_err(|error| {
                        CommandError::new(ErrorCode::InvalidTemplate, error.to_string())
                    })?;
                Ok(BlockEdit {
                    lines: block
                        .lines
                        .into_iter()
                        .map(|line| line.into_iter().map(i64::from).collect())
                        .collect(),
                    style,
                    hidden: block.hidden,
                })
            })
            .collect::<Result<Vec<_>, CommandError>>()?;
        ae_captions::set_blocks(store, asset, edits)?;
        Ok(())
    })
    .await
}

/// Gives an edited block back to the automatic segmentation.
#[tauri::command]
pub async fn unpin_caption_block(
    app: AppHandle,
    asset_id: u32,
    operation_id: u32,
) -> Result<CaptionsView, CommandError> {
    captions_edit(app, asset_id, move |store, asset| {
        ae_captions::unpin(store, asset, OpId(i64::from(operation_id)))?;
        Ok(())
    })
    .await
}

/// The templates that ship with the app, as JSON, in gallery order.
#[tauri::command]
pub fn caption_templates() -> Result<Vec<String>, CommandError> {
    ae_subtitles::builtin_templates().iter().map(json).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum EmbeddingView {
    Installable,
    Editable,
    PreviewAndPrint,
    Restricted,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FontFaceView {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    pub embedding: EmbeddingView,
    pub license: Option<String>,
    pub license_url: Option<String>,
    pub copyright: Option<String>,
}

impl From<&FontFace> for FontFaceView {
    fn from(face: &FontFace) -> Self {
        Self {
            family: face.family.clone(),
            weight: face.weight,
            italic: face.italic,
            embedding: match face.embedding {
                Embedding::Installable => EmbeddingView::Installable,
                Embedding::Editable => EmbeddingView::Editable,
                Embedding::PreviewAndPrint => EmbeddingView::PreviewAndPrint,
                Embedding::Restricted => EmbeddingView::Restricted,
                Embedding::Unknown => EmbeddingView::Unknown,
            },
            license: face.license.clone(),
            license_url: face.license_url.clone(),
            copyright: face.copyright.clone(),
        }
    }
}

/// An imported font: its file name, where the preview reads it, and what it
/// says about its licence.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FontView {
    pub file_name: String,
    pub url: String,
    pub faces: Vec<FontFaceView>,
}

fn font_view(app: &AppHandle, font: &ImportedFont) -> FontView {
    let file_name = font
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    // The webview reads the file through the stream protocol, by an id.
    let id = format!(
        "font-{}",
        file_name.replace(|c: char| !c.is_ascii_alphanumeric(), "_")
    );
    app.state::<MediaRegistry>()
        .register(&id, font.path.clone());
    FontView {
        url: url_for(&id),
        file_name,
        faces: font.faces.iter().map(FontFaceView::from).collect(),
    }
}

/// The fonts the user imported. Those that ship with the app are not listed:
/// the interface has them.
#[tauri::command]
pub async fn caption_fonts(app: AppHandle) -> Result<Vec<FontView>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let folder = app.state::<AppState>().paths.fonts();
        let fonts = ae_captions::imported_fonts(&folder)?;
        Ok(fonts.iter().map(|font| font_view(&app, font)).collect())
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// Imports the TTF or OTF file at `path`. The answer carries what the font
/// says about its licence, which the interface shows before it is used.
#[tauri::command]
pub async fn import_caption_font(app: AppHandle, path: String) -> Result<FontView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let folder = app.state::<AppState>().paths.fonts();
        let font = ae_captions::import_font(std::path::Path::new(&path), &folder)?;
        tracing::info!(font = %font.path.display(), "font imported");
        Ok(font_view(&app, &font))
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_core::media::{MediaFlags, MediaInfo, VideoStream};
    use ae_core::time::{Micros, Rational};

    #[test]
    fn the_preview_lays_subtitles_out_at_the_proportions_of_the_format() {
        let dir = std::env::temp_dir().join(format!(
            "pareceredit-legendas-formato-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut store =
            ProjectStore::create(&dir.join("projeto.autoedit"), "projeto", "test").unwrap();
        let info = MediaInfo {
            container: "mp4".into(),
            duration: Micros(10_000_000),
            start_time: Micros::ZERO,
            size_bytes: 1,
            video: Some(VideoStream {
                index: 0,
                codec: "h264".into(),
                width: 1920,
                height: 1080,
                pix_fmt: Some("yuv420p".into()),
                frame_rate: Rational::new(30, 1).ok(),
                avg_frame_rate: Rational::new(30, 1).ok(),
                color_transfer: None,
                color_primaries: None,
                color_space: None,
                color_range: None,
                rotation: 0,
                dolby_vision: false,
                duration: None,
            }),
            audio: Vec::new(),
        };
        let asset = store
            .add_asset(ae_store::NewAsset {
                original_path: "C:\\vídeos\\fala.mp4",
                fast_hash: "hash",
                probe: &info,
                flags: MediaFlags::default(),
            })
            .unwrap();
        let shown = view(&store, &asset).unwrap();
        assert_eq!((shown.width, shown.height), (1920, 1080));
        ae_frame::reframe::set_format(
            &mut store,
            &asset,
            Some((ae_frame::Aspect::Vertical, ae_frame::FollowMode::Center)),
            false,
        )
        .unwrap();
        let shown = view(&store, &asset).unwrap();
        // The 9:16 window of 1920×1080, as the Original preset exports it.
        assert_eq!((shown.width, shown.height), (608, 1080));
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
