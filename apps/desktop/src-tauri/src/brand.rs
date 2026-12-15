//! Brand kits in the app: the kits in `%APPDATA%\ParecerEdit\brands` and
//! the kit applied to a video (docs/adr/0022-decisoes-da-sprint-10.md,
//! items 14 to 19).

use std::path::Path;

use ae_brand::{BrandError, BrandKit, KitFile, Kits};
use ae_core::project::MediaAsset;
use ae_store::ProjectStore;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::captions::asset_of;
use crate::dto::{CommandError, ErrorCode};
use crate::state::AppState;

/// The colours of a kit, as `#RRGGBB` or `#RRGGBBAA`.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BrandColoursView {
    pub primary: String,
    pub secondary: String,
    pub text: String,
    pub accent: String,
}

/// The logo of a kit and where it goes by default, as fractions of the
/// output.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BrandLogoView {
    /// Name of the copy in the kit's folder.
    pub file: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub opacity: f32,
}

/// The subtitle template of a kit: a built-in one and what the kit changes.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BrandTemplateView {
    pub base: String,
    pub font_family: Option<String>,
    pub text: Option<String>,
    pub outline: Option<String>,
    pub highlight: Option<String>,
}

/// One brand kit, as `kit.json` keeps it.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BrandKitView {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub colours: BrandColoursView,
    pub fonts: Vec<String>,
    pub logo: Option<BrandLogoView>,
    pub intro: Option<String>,
    pub outro: Option<String>,
    pub template: BrandTemplateView,
    pub glossary: Vec<String>,
}

/// The kit applied to one video, as the project keeps it.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AssetBrandView {
    pub kit_id: String,
    pub kit_name: String,
    /// The kit's folder is gone: the export will stop until the kit is
    /// applied again or taken off.
    pub missing: bool,
}

/// What a file imported into a kit is for.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum BrandFileView {
    Logo,
    Intro,
    Outro,
}

impl From<BrandFileView> for KitFile {
    fn from(view: BrandFileView) -> Self {
        match view {
            BrandFileView::Logo => KitFile::Logo,
            BrandFileView::Intro => KitFile::Intro,
            BrandFileView::Outro => KitFile::Outro,
        }
    }
}

/// The two types have the same fields and serde names, colours included
/// (`Rgba` is a `#RRGGBBAA` string), so the conversion goes through JSON;
/// a colour that is not hex is refused there.
fn kit_view(kit: &BrandKit) -> Result<BrandKitView, CommandError> {
    serde_json::to_value(kit)
        .and_then(serde_json::from_value)
        .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))
}

fn kit_from(view: &BrandKitView) -> Result<BrandKit, CommandError> {
    serde_json::to_value(view)
        .and_then(serde_json::from_value)
        .map_err(|error| CommandError::new(ErrorCode::InvalidValue, error.to_string()))
}

async fn blocking<T: Send + 'static>(
    app: AppHandle,
    work: impl FnOnce(&AppState, Kits) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let kits = Kits::new(state.paths.brands());
        work(&state, kits)
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// Every kit, by name.
#[tauri::command]
pub async fn brand_kits(app: AppHandle) -> Result<Vec<BrandKitView>, CommandError> {
    blocking(app, |_, kits| kits.list()?.iter().map(kit_view).collect()).await
}

/// A new kit named `name`, with the default colours and template.
#[tauri::command]
pub async fn create_brand_kit(app: AppHandle, name: String) -> Result<BrandKitView, CommandError> {
    blocking(app, move |_, kits| kit_view(&kits.create(&name)?)).await
}

/// Saves `kit` as it is. Its files are only those imported into it.
#[tauri::command]
pub async fn save_brand_kit(
    app: AppHandle,
    kit: BrandKitView,
) -> Result<BrandKitView, CommandError> {
    blocking(app, move |_, kits| {
        let mut kit = kit_from(&kit)?;
        kit.glossary = BrandKit::clean_glossary(&kit.glossary);
        kits.save(&kit)?;
        kit_view(&kits.load(&kit.id)?)
    })
    .await
}

/// Deletes the kit `id` and its copies. The videos it was applied to keep
/// their logo until the kit is taken off; their export stops with its name.
#[tauri::command]
pub async fn delete_brand_kit(app: AppHandle, id: String) -> Result<(), CommandError> {
    blocking(app, move |_, kits| Ok(kits.delete(&id)?)).await
}

/// Copies `path` into the kit `id` as its logo, opener or closer. The
/// original is only read.
#[tauri::command]
pub async fn import_brand_file(
    app: AppHandle,
    id: String,
    what: BrandFileView,
    path: String,
) -> Result<BrandKitView, CommandError> {
    blocking(app, move |state, kits| {
        kit_view(&kits.import(&state.tools.ffprobe, &id, what.into(), Path::new(&path))?)
    })
    .await
}

/// Takes the logo, the opener or the closer out of the kit `id`.
#[tauri::command]
pub async fn remove_brand_file(
    app: AppHandle,
    id: String,
    what: BrandFileView,
) -> Result<BrandKitView, CommandError> {
    blocking(app, move |_, kits| {
        kit_view(&kits.remove_file(&id, what.into())?)
    })
    .await
}

fn asset_brand_view(
    store: &ProjectStore,
    asset: &MediaAsset,
) -> Result<Option<AssetBrandView>, CommandError> {
    let brand = ae_brand::brand_of(&store.operations(Some(asset.id))?)?;
    Ok(brand.map(|brand| AssetBrandView {
        missing: !Path::new(&brand.folder).is_dir(),
        kit_id: brand.kit_id,
        kit_name: brand.kit_name,
    }))
}

async fn brand_edit(
    app: AppHandle,
    asset_id: u32,
    action: impl FnOnce(&AppState, &mut ProjectStore, &MediaAsset, &Kits) -> Result<(), CommandError>
        + Send
        + 'static,
) -> Result<Option<AssetBrandView>, CommandError> {
    blocking(app, move |state, kits| {
        let mut guard = state.project();
        let open = guard
            .as_mut()
            .ok_or_else(|| CommandError::new(ErrorCode::NoProject, "no project is open"))?;
        let asset = asset_of(&open.store, asset_id)?;
        action(state, &mut open.store, &asset, &kits)?;
        asset_brand_view(&open.store, &asset)
    })
    .await
}

/// The kit applied to the video `asset_id`, if any.
#[tauri::command]
pub async fn asset_brand(
    app: AppHandle,
    asset_id: u32,
) -> Result<Option<AssetBrandView>, CommandError> {
    brand_edit(app, asset_id, |_, _, _, _| Ok(())).await
}

/// Applies the kit `id` to the video: its subtitle template, its logo and
/// its openers. One undoable step; it replaces a kit applied before.
#[tauri::command]
pub async fn apply_brand_kit(
    app: AppHandle,
    asset_id: u32,
    id: String,
) -> Result<Option<AssetBrandView>, CommandError> {
    brand_edit(app, asset_id, move |state, store, asset, kits| {
        ae_brand::apply_kit(store, asset, kits, &state.tools.ffprobe, &id)?;
        Ok(())
    })
    .await
}

/// Takes the kit off the video, with its logo. The subtitle template stays.
#[tauri::command]
pub async fn remove_brand_kit(
    app: AppHandle,
    asset_id: u32,
) -> Result<Option<AssetBrandView>, CommandError> {
    brand_edit(app, asset_id, |_, store, asset, _| {
        ae_brand::remove_kit(store, asset)?;
        Ok(())
    })
    .await
}

impl From<BrandError> for CommandError {
    fn from(error: BrandError) -> Self {
        let detail = error.to_string();
        match error {
            BrandError::Store(error) => error.into(),
            BrandError::Captions(error) => error.into(),
            BrandError::Tracks(error) => error.into(),
            BrandError::Io { .. } => Self::new(ErrorCode::Io, detail),
            BrandError::KitMissing(_) | BrandError::MissingFile { .. } => {
                Self::new(ErrorCode::MissingFile, detail)
            }
            BrandError::Corrupt { .. } => Self::new(ErrorCode::Corrupt, detail),
            BrandError::Invalid(_) | BrandError::UnknownTemplate(_) => {
                Self::new(ErrorCode::InvalidValue, detail)
            }
        }
    }
}

/// The glossary of the project followed by the kit's, when `asset` has a
/// kit (ADR 0022, item 17).
pub fn with_kit_glossary(
    store: &ProjectStore,
    asset: &MediaAsset,
    project: &[String],
) -> Result<Vec<String>, CommandError> {
    let brand = ae_brand::brand_of(&store.operations(Some(asset.id))?)?;
    Ok(ae_brand::glossary_with(project, brand.as_ref()))
}
