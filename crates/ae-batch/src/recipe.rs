//! Recipes: a saved set of steps and export settings, applied in one go to a
//! file or a folder. Each recipe is a JSON file in the recipes folder of the
//! user's settings, so the app and the CLI share them.

use std::path::{Path, PathBuf};

use ae_export::ExportSettings;
use ae_media::write_atomically;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::pipeline::Steps;

/// Version of the recipe file format.
pub const RECIPE_VERSION: u32 = 1;

/// Longest recipe name, in characters.
const MAX_NAME: usize = 60;

#[derive(Debug, Error)]
pub enum RecipeError {
    #[error("a recipe needs a name of 1 to {MAX_NAME} characters, without control characters")]
    InvalidName,
    #[error("there is no recipe called \"{0}\"")]
    NotFound(String),
    #[error("there is already a recipe called \"{0}\"")]
    Exists(String),
    #[error("the recipe does nothing: choose at least one step")]
    Empty,
    #[error("the recipe file {file} cannot be read: {message}")]
    Invalid { file: PathBuf, message: String },
    #[error("the recipe file {file} was made by a newer version (format {version})")]
    TooNew { file: PathBuf, version: u32 },
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}

/// A recipe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    pub name: String,
    #[serde(default = "first_version")]
    pub version: u32,
    #[serde(flatten)]
    pub steps: Steps,
    #[serde(default)]
    pub export: ExportSettings,
}

fn first_version() -> u32 {
    RECIPE_VERSION
}

impl Recipe {
    pub fn new(name: &str, steps: Steps, export: ExportSettings) -> Result<Self, RecipeError> {
        let recipe = Self {
            name: name.trim().to_owned(),
            version: RECIPE_VERSION,
            steps,
            export,
        };
        recipe.check()?;
        Ok(recipe)
    }

    fn check(&self) -> Result<(), RecipeError> {
        let length = self.name.chars().count();
        if length == 0 || length > MAX_NAME || self.name.chars().any(char::is_control) {
            return Err(RecipeError::InvalidName);
        }
        Ok(())
    }

    /// The name as it can appear in a file name.
    pub fn file_stem(&self) -> String {
        file_stem(&self.name)
    }
}

/// `name` with the characters Windows forbids in file names replaced, and
/// no dot or space at the end.
fn file_stem(name: &str) -> String {
    let stem: String = name
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c => c,
        })
        .collect();
    stem.trim_end_matches(['.', ' ']).to_owned()
}

/// The recipes found in the folder, and the files that could not be read.
#[derive(Debug, Default)]
pub struct Listed {
    pub recipes: Vec<Recipe>,
    pub broken: Vec<RecipeError>,
}

/// The recipes folder.
#[derive(Debug, Clone)]
pub struct RecipeStore {
    folder: PathBuf,
}

impl RecipeStore {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{}.json", file_stem(name)))
    }

    fn read(path: &Path) -> Result<Recipe, RecipeError> {
        let text = std::fs::read_to_string(path)?;
        let invalid = |message: String| RecipeError::Invalid {
            file: path.to_owned(),
            message,
        };
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|error| invalid(error.to_string()))?;
        let version = value
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(u64::from(RECIPE_VERSION));
        if version > u64::from(RECIPE_VERSION) {
            return Err(RecipeError::TooNew {
                file: path.to_owned(),
                version: u32::try_from(version).unwrap_or(u32::MAX),
            });
        }
        let recipe: Recipe =
            serde_json::from_value(value).map_err(|error| invalid(error.to_string()))?;
        recipe.check().map_err(|error| invalid(error.to_string()))?;
        Ok(recipe)
    }

    /// Every recipe, by name. A file that cannot be read is reported, not
    /// skipped, and does not hide the others.
    pub fn list(&self) -> Result<Listed, RecipeError> {
        let mut listed = Listed::default();
        let entries = match std::fs::read_dir(&self.folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(listed),
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            match Self::read(&path) {
                Ok(recipe) => listed.recipes.push(recipe),
                Err(error) => listed.broken.push(error),
            }
        }
        listed
            .recipes
            .sort_by_key(|recipe| recipe.name.to_lowercase());
        Ok(listed)
    }

    pub fn load(&self, name: &str) -> Result<Recipe, RecipeError> {
        let path = self.path(name);
        if !path.is_file() {
            return Err(RecipeError::NotFound(name.trim().to_owned()));
        }
        Self::read(&path)
    }

    /// Saves `recipe`; one with the same name is replaced only if `replace`.
    pub fn save(&self, recipe: &Recipe, replace: bool) -> Result<(), RecipeError> {
        recipe.check()?;
        if recipe.steps.is_empty() {
            return Err(RecipeError::Empty);
        }
        let path = self.path(&recipe.name);
        if path.exists() && !replace {
            return Err(RecipeError::Exists(recipe.name.clone()));
        }
        let text = serde_json::to_string_pretty(recipe).map_err(|error| RecipeError::Invalid {
            file: path.clone(),
            message: error.to_string(),
        })?;
        write_atomically(&path, |part| -> Result<(), RecipeError> {
            std::fs::write(part, text.as_bytes())?;
            Ok(())
        })
    }

    pub fn delete(&self, name: &str) -> Result<(), RecipeError> {
        let path = self.path(name);
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(RecipeError::NotFound(name.trim().to_owned()))
            }
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_safe_file_names() {
        assert_eq!(file_stem("Reels: rápido / 9x16?"), "Reels_ rápido _ 9x16_");
        assert_eq!(file_stem("aula. "), "aula");
    }
}
