//! What the project remembers about each analysis of a media file. The
//! result itself lives in the content-addressed cache.

use serde::{Deserialize, Serialize};

use crate::project::AssetId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisKind {
    Waveform,
    Loudness,
    Vad,
    Scenes,
    Breaths,
}

impl AnalysisKind {
    pub const ALL: [Self; 5] = [
        Self::Waveform,
        Self::Loudness,
        Self::Vad,
        Self::Scenes,
        Self::Breaths,
    ];

    /// Name used in cache folders, task labels and the project file.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Waveform => "waveform",
            Self::Loudness => "loudness",
            Self::Vad => "vad",
            Self::Scenes => "scenes",
            Self::Breaths => "breaths",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisStatus {
    Done,
    Failed,
}

/// One analysis of one asset, as last run for this project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalysisRecord {
    pub asset_id: AssetId,
    pub kind: AnalysisKind,
    /// Version of the algorithm that produced the result.
    pub algo_version: u32,
    /// Fingerprint of the parameters, for display and debugging; the cache
    /// key already depends on them.
    pub params_hash: String,
    pub cache_key: String,
    pub status: AnalysisStatus,
}
