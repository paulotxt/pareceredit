//! The kits on disk: `%APPDATA%\ParecerEdit\brands\<id>\kit.json`, with
//! the copies of the logo and of the openers next to it (ADR 0022, items
//! 14 and 15). A kit never points at a file of the user: what it uses is
//! copied in when it is imported, and the original is only read.

use std::path::{Path, PathBuf};

use ae_subtitles::{builtin_template, Rgba, Template};
use serde::{Deserialize, Serialize};

use crate::BrandError;

/// Version of `kit.json`.
pub const KIT_VERSION: u32 = 1;
const KIT_FILE: &str = "kit.json";
/// Longest glossary of a kit, in terms: the prompt of the transcription is
/// short, and the project's own terms come first.
pub const MAX_GLOSSARY: usize = 200;

/// The colours of the brand.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Colours {
    pub primary: Rgba,
    pub secondary: Rgba,
    pub text: Rgba,
    pub accent: Rgba,
}

impl Default for Colours {
    fn default() -> Self {
        Self {
            primary: Rgba(0x1F, 0x2A, 0x44, 255),
            secondary: Rgba(0, 0, 0, 255),
            text: Rgba(255, 255, 255, 255),
            accent: Rgba(0xFF, 0xC8, 0x2E, 255),
        }
    }
}

/// The logo and where it goes by default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Logo {
    /// Name of the copy inside the kit's folder.
    pub file: String,
    /// Centre, as fractions of the width and height of the output.
    pub x: f32,
    pub y: f32,
    /// Width as a fraction of the width of the output.
    pub width: f32,
    pub opacity: f32,
}

/// The subtitle template of the kit: a built-in template and what the kit
/// changes in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KitTemplate {
    /// Id of a built-in template.
    pub base: String,
    #[serde(default)]
    pub font_family: Option<String>,
    #[serde(default)]
    pub text: Option<Rgba>,
    #[serde(default)]
    pub outline: Option<Rgba>,
    #[serde(default)]
    pub highlight: Option<Rgba>,
}

/// One kit, as `kit.json` keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrandKit {
    pub version: u32,
    /// Name of the kit's folder.
    pub id: String,
    pub name: String,
    pub colours: Colours,
    /// Families of the fonts of the brand, imported into the fonts of the
    /// app.
    #[serde(default)]
    pub fonts: Vec<String>,
    #[serde(default)]
    pub logo: Option<Logo>,
    /// Names of the copies of the opener and the closer in the kit's folder.
    #[serde(default)]
    pub intro: Option<String>,
    #[serde(default)]
    pub outro: Option<String>,
    pub template: KitTemplate,
    #[serde(default)]
    pub glossary: Vec<String>,
}

impl BrandKit {
    /// The kit's subtitle template: the built-in base with the kit's font
    /// and colours. The id names the kit, so the interface can tell it from
    /// the base.
    pub fn subtitle_template(&self) -> Result<Template, BrandError> {
        let mut template = builtin_template(&self.template.base)
            .ok_or_else(|| BrandError::UnknownTemplate(self.template.base.clone()))?;
        template.id = format!("brand:{}", self.id);
        template.name = self.name.clone();
        let style = &mut template.style;
        if let Some(family) = &self.template.font_family {
            style.font_family = family.clone();
        }
        if let Some(text) = self.template.text {
            style.color = text;
        }
        if let (Some(colour), Some(outline)) = (self.template.outline, style.outline.as_mut()) {
            outline.color = colour;
        }
        if let (Some(colour), Some(highlight)) = (self.template.highlight, style.highlight.as_mut())
        {
            highlight.color = colour;
        }
        template
            .validate()
            .map_err(|error| BrandError::Invalid(format!("the subtitle template: {error}")))?;
        Ok(template)
    }

    /// The glossary, one term per entry, trimmed, without empty or repeated
    /// terms.
    pub fn clean_glossary(terms: &[String]) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        terms
            .iter()
            .map(|term| term.trim().to_owned())
            .filter(|term| !term.is_empty() && seen.insert(term.to_lowercase()))
            .collect()
    }

    fn check(&self) -> Result<(), BrandError> {
        if self.name.trim().is_empty() {
            return Err(BrandError::Invalid("the kit needs a name".into()));
        }
        if let Some(logo) = &self.logo {
            let inside = |value: f32| (0.0..=1.0).contains(&value);
            if !inside(logo.x) || !inside(logo.y) || !inside(logo.opacity) {
                return Err(BrandError::Invalid(
                    "the logo is outside the picture or its opacity outside 0 to 100%".into(),
                ));
            }
            if !(ae_tracks::overlay::MIN_WIDTH..=1.0).contains(&logo.width) {
                return Err(BrandError::Invalid(
                    "the logo width is outside 2% to 100%".into(),
                ));
            }
        }
        if self.glossary.len() > MAX_GLOSSARY {
            return Err(BrandError::Invalid(format!(
                "the glossary has {} terms, more than {MAX_GLOSSARY}",
                self.glossary.len()
            )));
        }
        self.subtitle_template().map(|_| ())
    }
}

/// What a file imported into a kit is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KitFile {
    Logo,
    Intro,
    Outro,
}

impl KitFile {
    fn stem(self) -> &'static str {
        match self {
            Self::Logo => "logo",
            Self::Intro => "abertura",
            Self::Outro => "encerramento",
        }
    }
}

/// The folder of every kit.
#[derive(Debug, Clone)]
pub struct Kits {
    root: PathBuf,
}

impl Kits {
    /// `root` is `%APPDATA%\ParecerEdit\brands` in the app.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The folder of the kit `id`. An id is a plain folder name: anything
    /// else is refused, so no path leaves the kits' folder.
    pub fn folder(&self, id: &str) -> Result<PathBuf, BrandError> {
        let plain = !id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !plain {
            return Err(BrandError::Invalid(format!(
                "`{id}` is not the id of a kit"
            )));
        }
        Ok(self.root.join(id))
    }

    /// A new kit named `name`, written at once, with the colours and the
    /// template of a plain start.
    pub fn create(&self, name: &str) -> Result<BrandKit, BrandError> {
        let slug: String = name
            .trim()
            .to_lowercase()
            .chars()
            .map(|c| match c {
                'á' | 'à' | 'â' | 'ã' => 'a',
                'é' | 'ê' => 'e',
                'í' => 'i',
                'ó' | 'ô' | 'õ' => 'o',
                'ú' | 'ü' => 'u',
                'ç' => 'c',
                c if c.is_ascii_alphanumeric() => c,
                _ => '-',
            })
            .collect::<String>()
            .split('-')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let slug = if slug.is_empty() {
            "kit".to_owned()
        } else {
            slug
        };
        let slug: String = slug.chars().take(40).collect();
        let mut id = slug.clone();
        let mut number = 2;
        while self.root.join(&id).exists() {
            id = format!("{slug}-{number}");
            number += 1;
        }
        let kit = BrandKit {
            version: KIT_VERSION,
            id,
            name: name.trim().to_owned(),
            colours: Colours::default(),
            fonts: Vec::new(),
            logo: None,
            intro: None,
            outro: None,
            template: KitTemplate {
                base: "social-media".into(),
                font_family: None,
                text: None,
                outline: None,
                highlight: None,
            },
            glossary: Vec::new(),
        };
        self.save(&kit)?;
        Ok(kit)
    }

    /// Writes `kit` after checking it. Its files must already be in its
    /// folder.
    pub fn save(&self, kit: &BrandKit) -> Result<(), BrandError> {
        kit.check()?;
        let folder = self.folder(&kit.id)?;
        for file in [
            kit.logo.as_ref().map(|logo| &logo.file),
            kit.intro.as_ref(),
            kit.outro.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if !folder.join(file).is_file() {
                return Err(BrandError::MissingFile {
                    kit: kit.name.clone(),
                    file: file.clone(),
                });
            }
        }
        let mut kit = kit.clone();
        kit.glossary = BrandKit::clean_glossary(&kit.glossary);
        let text = serde_json::to_string_pretty(&kit)
            .map_err(|error| BrandError::Invalid(error.to_string()))?;
        let path = folder.join(KIT_FILE);
        ae_media::write_atomically(&path, |part| std::fs::write(part, text.as_bytes())).map_err(
            |source| BrandError::Io {
                path: path.display().to_string(),
                source,
            },
        )
    }

    /// The kit `id`. A kit that is gone is an error that says so.
    pub fn load(&self, id: &str) -> Result<BrandKit, BrandError> {
        let path = self.folder(id)?.join(KIT_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(BrandError::KitMissing(id.to_owned()))
            }
            Err(source) => {
                return Err(BrandError::Io {
                    path: path.display().to_string(),
                    source,
                })
            }
        };
        let kit: BrandKit = serde_json::from_str(&text).map_err(|error| BrandError::Corrupt {
            kit: id.to_owned(),
            reason: error.to_string(),
        })?;
        if kit.version != KIT_VERSION || kit.id != id {
            return Err(BrandError::Corrupt {
                kit: id.to_owned(),
                reason: format!("version {} of kit `{}`", kit.version, kit.id),
            });
        }
        Ok(kit)
    }

    /// Every kit, by name. A kit that cannot be read is an error that names
    /// its folder, never left out in silence.
    pub fn list(&self) -> Result<Vec<BrandKit>, BrandError> {
        let entries = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => {
                return Err(BrandError::Io {
                    path: self.root.display().to_string(),
                    source,
                })
            }
        };
        let mut kits = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|source| BrandError::Io {
                path: self.root.display().to_string(),
                source,
            })?;
            let id = entry.file_name().to_string_lossy().into_owned();
            // A folder left by an interrupted write, or anything that is not
            // a kit, is not listed.
            if !entry.path().join(KIT_FILE).is_file() || self.folder(&id).is_err() {
                continue;
            }
            kits.push(self.load(&id)?);
        }
        kits.sort_by_key(|kit| kit.name.to_lowercase());
        Ok(kits)
    }

    /// Removes the kit `id` and its copies. Projects that used it stop at
    /// the export with its name (ADR 0022, item 19).
    pub fn delete(&self, id: &str) -> Result<(), BrandError> {
        let folder = self.folder(id)?;
        if !folder.join(KIT_FILE).is_file() {
            return Err(BrandError::KitMissing(id.to_owned()));
        }
        std::fs::remove_dir_all(&folder).map_err(|source| BrandError::Io {
            path: folder.display().to_string(),
            source,
        })
    }

    /// Copies `source` into the kit as its logo, opener or closer and
    /// returns the kit with it. The original is only read. A logo must be a
    /// still picture and an opener or closer a video, which `ffprobe`
    /// checks.
    pub fn import(
        &self,
        ffprobe: &Path,
        id: &str,
        what: KitFile,
        source: &Path,
    ) -> Result<BrandKit, BrandError> {
        let mut kit = self.load(id)?;
        let probed = ae_tracks::probe_file(ffprobe, source)?.file;
        match what {
            KitFile::Logo if !probed.image => {
                return Err(BrandError::Invalid(format!(
                    "{} is not a picture (PNG or JPEG)",
                    probed.name()
                )))
            }
            KitFile::Intro | KitFile::Outro if probed.image || !probed.has_picture() => {
                return Err(BrandError::Invalid(format!(
                    "{} is not a video",
                    probed.name()
                )))
            }
            _ => {}
        }
        let extension = source
            .extension()
            .map(|extension| extension.to_string_lossy().to_lowercase())
            .filter(|extension| extension.chars().all(|c| c.is_ascii_alphanumeric()))
            .unwrap_or_else(|| "bin".into());
        let name = format!("{}.{extension}", what.stem());
        let folder = self.folder(id)?;
        let target = folder.join(&name);
        // Never write over the file being imported.
        let canonical = |path: &Path| std::fs::canonicalize(path).ok();
        if target.exists() && canonical(source) == canonical(&target) {
            return Err(BrandError::Invalid(
                "the file is already the kit's own copy".into(),
            ));
        }
        // An earlier copy under another extension goes.
        for old in [
            kit.logo.as_ref().map(|logo| logo.file.clone()),
            kit.intro.clone(),
            kit.outro.clone(),
        ]
        .into_iter()
        .flatten()
        .filter(|old| old.starts_with(what.stem()) && *old != name)
        {
            let _ = std::fs::remove_file(folder.join(old));
        }
        ae_media::write_atomically(&target, |part| std::fs::copy(source, part).map(|_| ()))
            .map_err(|source| BrandError::Io {
                path: target.display().to_string(),
                source,
            })?;
        match what {
            KitFile::Logo => {
                let logo = kit.logo.take().unwrap_or(Logo {
                    file: String::new(),
                    x: 0.88,
                    y: 0.12,
                    width: 0.14,
                    opacity: 1.0,
                });
                kit.logo = Some(Logo { file: name, ..logo });
            }
            KitFile::Intro => kit.intro = Some(name),
            KitFile::Outro => kit.outro = Some(name),
        }
        self.save(&kit)?;
        Ok(kit)
    }

    /// Takes the logo, opener or closer out of the kit.
    pub fn remove_file(&self, id: &str, what: KitFile) -> Result<BrandKit, BrandError> {
        let mut kit = self.load(id)?;
        let old = match what {
            KitFile::Logo => kit.logo.take().map(|logo| logo.file),
            KitFile::Intro => kit.intro.take(),
            KitFile::Outro => kit.outro.take(),
        };
        self.save(&kit)?;
        if let Some(old) = old {
            let path = self.folder(id)?.join(old);
            std::fs::remove_file(&path).map_err(|source| BrandError::Io {
                path: path.display().to_string(),
                source,
            })?;
        }
        Ok(kit)
    }
}
