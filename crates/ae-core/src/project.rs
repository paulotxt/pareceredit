//! A project and the media it references (docs/ESPECIFICACAO.md section 4).

use serde::{Deserialize, Serialize};

use crate::media::{MediaFlags, MediaInfo};
use crate::time::Micros;

/// Identifier of a media asset inside one project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AssetId(pub i64);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub schema_version: u32,
    /// Version of the app that created the project.
    pub app_version: String,
    /// Milliseconds since the Unix epoch.
    pub created_at_ms: i64,
}

/// A proxy stored in the content-addressed cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyRef {
    pub cache_key: String,
    pub width: u32,
    pub height: u32,
}

/// An imported media file. The original is only ever read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaAsset {
    pub id: AssetId,
    pub original_path: String,
    /// Content fingerprint used for cache keys and to find a moved file again.
    pub fast_hash: String,
    pub probe: MediaInfo,
    /// Presentation time of the first sample, removed when times are normalised.
    pub offset: Micros,
    pub flags: MediaFlags,
    /// Which audio track (0-based, among the audio tracks) carries the voice.
    pub voice_track: u32,
    pub proxy: Option<ProxyRef>,
}
