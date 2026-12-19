//! Ducking: the music goes down under the speech (ADR 0019, items 7 to 10).
//!
//! The envelope is never stored. It is derived, every time it is needed,
//! from the voice activity of the video and the cuts as they are now: when
//! a cut changes, the music follows the speech. What is stored are the
//! settings, and the adjustments of single regions, anchored in the source
//! so that they follow the speech too.

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::{AssetId, MediaAsset};
use ae_core::time::Micros;
use ae_core::timemap::TimeMap;
use ae_effects::suggest::speech_in_output;
use ae_store::{Applied, Change, ProjectStore};
use serde::{Deserialize, Serialize};

use crate::common::{self, Track, TracksError};

pub const DEFAULT_DEPTH_DB: f32 = 15.0;
pub const MIN_DEPTH_DB: f32 = 6.0;
pub const MAX_DEPTH_DB: f32 = 30.0;
pub const DEFAULT_ATTACK_MS: u32 = 250;
pub const DEFAULT_RELEASE_MS: u32 = 500;
pub const MIN_RAMP_MS: u32 = 50;
pub const MAX_RAMP_MS: u32 = 2000;
/// Silence that is added to the two ramps before two stretches of speech
/// become separate regions: shorter gaps stay down, so the music does not
/// pump between two sentences.
pub const HOLD_US: i64 = 300_000;

const SETTINGS: &str = "ducking settings";
const ADJUSTMENT: &str = "ducking adjustment";
/// The key of the parameters of an adjustment of the sequence, which sets
/// it apart from the settings of the sequence (ADR 0029, item 17).
const REGION_KEY: &str = "region";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DuckingParams {
    pub enabled: bool,
    /// How far the music goes down under the speech.
    pub depth_db: f32,
    /// The music goes down during this time, ending where the speech starts.
    pub attack_ms: u32,
    /// The music comes back during this time, starting where the speech ends.
    pub release_ms: u32,
}

impl Default for DuckingParams {
    fn default() -> Self {
        Self {
            enabled: true,
            depth_db: DEFAULT_DEPTH_DB,
            attack_ms: DEFAULT_ATTACK_MS,
            release_ms: DEFAULT_RELEASE_MS,
        }
    }
}

impl DuckingParams {
    fn check(&self) -> Result<(), TracksError> {
        if !(MIN_DEPTH_DB..=MAX_DEPTH_DB).contains(&self.depth_db) {
            return Err(TracksError::Invalid("the depth is outside 6 to 30 dB"));
        }
        let ramps = MIN_RAMP_MS..=MAX_RAMP_MS;
        if !ramps.contains(&self.attack_ms) || !ramps.contains(&self.release_ms) {
            return Err(TracksError::Invalid("a ramp is outside 50 to 2000 ms"));
        }
        Ok(())
    }
}

/// How one region was adjusted by the user.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RegionChoice {
    Depth {
        depth_db: f32,
    },
    /// The music stays up over this region.
    Off,
}

/// One stretch where the music goes down, in output time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DuckRegion {
    /// Source time of the first speech of the region: where an adjustment
    /// of the region is anchored.
    pub source_at: i64,
    pub attack_start: i64,
    pub speech_start: i64,
    pub speech_end: i64,
    pub release_end: i64,
    /// Zero when the region was turned off.
    pub depth_db: f32,
    /// Set by an adjustment of the user, not by the settings.
    pub adjusted: bool,
}

/// Half a raised cosine: 0 at 0, 1 at 1, with no corner at either end.
fn ease(x: f64) -> f64 {
    0.5 - 0.5 * (std::f64::consts::PI * x.clamp(0.0, 1.0)).cos()
}

impl DuckRegion {
    /// The linear gain of the music at `t_us`.
    pub fn gain_at(&self, t_us: f64) -> f32 {
        if self.depth_db <= 0.0
            || t_us < self.attack_start as f64
            || t_us >= self.release_end as f64
        {
            return 1.0;
        }
        let low = 10f64.powf(-f64::from(self.depth_db) / 20.0);
        let gain = if t_us < self.speech_start as f64 {
            let span = (self.speech_start - self.attack_start).max(1) as f64;
            1.0 + (low - 1.0) * ease((t_us - self.attack_start as f64) / span)
        } else if t_us <= self.speech_end as f64 {
            low
        } else {
            let span = (self.release_end - self.speech_end).max(1) as f64;
            low + (1.0 - low) * ease((t_us - self.speech_end as f64) / span)
        };
        gain as f32
    }
}

/// Whether `op` holds the settings of the ducking of a timeline: on the
/// timeline of a video or on the sequence, and not an adjustment of one
/// region of the sequence (ADR 0029, item 17).
fn is_settings(op: &Operation) -> bool {
    op.kind == OpKind::Ducking
        && matches!(op.anchor, Anchor::Timeline { .. } | Anchor::Sequence { .. })
        && op.params.get(REGION_KEY).is_none()
}

/// The settings of `operations`, or the defaults when there are none.
pub fn settings(operations: &[Operation]) -> Result<DuckingParams, TracksError> {
    match operations.iter().find(|op| is_settings(op)) {
        Some(op) => common::params(op, SETTINGS),
        None => Ok(DuckingParams::default()),
    }
}

/// The adjustments of single regions: the source instant each is anchored
/// to, and the choice.
pub fn adjustments(operations: &[Operation]) -> Result<Vec<(i64, RegionChoice)>, TracksError> {
    operations
        .iter()
        .filter(|op| op.kind == OpKind::Ducking && op.state == OpState::Accepted)
        .filter_map(|op| match op.anchor {
            Anchor::Source { at, .. } => Some((at.0, op)),
            _ => None,
        })
        .map(|(at, op)| Ok((at, common::params(op, ADJUSTMENT)?)))
        .collect()
}

/// The regions where the music goes down, for the cuts of `map`, the
/// `speech` of the source and the settings and adjustments of the user.
pub fn regions(
    map: &TimeMap,
    speech: &[SourceRange],
    params: &DuckingParams,
    adjustments: &[(i64, RegionChoice)],
) -> Vec<DuckRegion> {
    let anchored: Vec<(i64, RegionChoice)> = adjustments
        .iter()
        .filter_map(|&(at, choice)| Some((map.to_output(Micros(at))?.0, choice)))
        .collect();
    regions_in_output(&speech_in_output(map, speech), params, &anchored, |at| {
        map.to_source(Micros(at)).map_or(at, |source| source.0)
    })
}

/// The regions for `speech` already in output time, sorted: the stretches
/// of the sequence, where each clip brings its own (ADR 0025, item 18).
/// `anchored` are the adjustments at their output instants; `to_source`
/// gives the instant a region's adjustment would be anchored to.
pub fn regions_in_output(
    speech: &[(i64, i64)],
    params: &DuckingParams,
    anchored: &[(i64, RegionChoice)],
    to_source: impl Fn(i64) -> i64,
) -> Vec<DuckRegion> {
    if !params.enabled {
        return Vec::new();
    }
    let attack = i64::from(params.attack_ms) * 1000;
    let release = i64::from(params.release_ms) * 1000;
    let mut merged: Vec<(i64, i64)> = Vec::new();
    for &(start, end) in speech {
        match merged.last_mut() {
            Some(last) if start - last.1 < attack + release + HOLD_US => {
                last.1 = last.1.max(end);
            }
            _ => merged.push((start, end)),
        }
    }
    merged
        .into_iter()
        .map(|(start, end)| {
            let choice = anchored
                .iter()
                .filter(|(at, _)| (start..=end).contains(at))
                .min_by_key(|(at, _)| *at)
                .map(|(_, choice)| *choice);
            let depth_db = match choice {
                Some(RegionChoice::Depth { depth_db }) => depth_db,
                Some(RegionChoice::Off) => 0.0,
                None => params.depth_db,
            };
            DuckRegion {
                source_at: to_source(start),
                attack_start: start - attack,
                speech_start: start,
                speech_end: end,
                release_end: end + release,
                depth_db,
                adjusted: choice.is_some(),
            }
        })
        .collect()
}

/// The gain at `t_us` of the music under `regions`.
pub fn gain_at(regions: &[DuckRegion], t_us: f64) -> f32 {
    let index = regions.partition_point(|region| (region.release_end as f64) <= t_us);
    regions
        .get(index)
        .map_or(1.0, |region| region.gain_at(t_us))
}

/// Reads the gain along increasing times without searching again.
pub struct DuckCursor<'a> {
    regions: &'a [DuckRegion],
    next: usize,
}

impl<'a> DuckCursor<'a> {
    pub fn new(regions: &'a [DuckRegion]) -> Self {
        Self { regions, next: 0 }
    }

    /// The gain at `t_us`; calls must not go back in time.
    pub fn gain_at(&mut self, t_us: f64) -> f32 {
        while self
            .regions
            .get(self.next)
            .is_some_and(|region| (region.release_end as f64) <= t_us)
        {
            self.next += 1;
        }
        self.regions
            .get(self.next)
            .map_or(1.0, |region| region.gain_at(t_us))
    }
}

/// The speech of `asset`, from the voice activity in the analysis cache:
/// nothing for a video without sound, an error when it is not analysed yet.
pub fn speech_of(
    asset: &MediaAsset,
    cache_root: &std::path::Path,
) -> Result<Vec<SourceRange>, TracksError> {
    let subject = ae_cuts::subject(asset);
    if subject.voice_track.is_none() {
        return Ok(Vec::new());
    }
    let all = ae_analysis::jobs(cache_root, &subject, &ae_analysis::Versions::default());
    let job = all
        .iter()
        .find(|job| job.kind == ae_core::analysis::AnalysisKind::Vad && job.is_cached())
        .ok_or(TracksError::NotAnalysed)?;
    let activity = ae_analysis::load_voice_activity(&job.path)
        .map_err(|error| TracksError::Analysis(error.to_string()))?;
    Ok(activity.speech_ranges(&ae_analysis::VadParams::default()))
}

/// Everything that decides where the music of `asset` goes down, for the
/// cuts of `map`: settings, adjustments and the speech of the cache. The
/// speech is read only when a piece of music is ducked.
pub fn for_asset(
    operations: &[Operation],
    asset: &MediaAsset,
    map: &TimeMap,
    cache_root: &std::path::Path,
) -> Result<Vec<DuckRegion>, TracksError> {
    let params = settings(operations)?;
    let ducked = crate::music::clips(operations)?
        .iter()
        .any(|clip| clip.params.ducked);
    if !params.enabled || !ducked {
        return Ok(Vec::new());
    }
    let speech = speech_of(asset, cache_root)?;
    Ok(regions(map, &speech, &params, &adjustments(operations)?))
}

fn settings_op(store: &ProjectStore, track: Track<'_>) -> Result<Option<Operation>, TracksError> {
    Ok(common::on_timeline(store, track, OpKind::Ducking)?
        .into_iter()
        .find(is_settings))
}

/// Stores the settings of the ducking of `track`: one command.
pub fn set_ducking<'a>(
    store: &mut ProjectStore,
    track: impl Into<Track<'a>>,
    params: DuckingParams,
) -> Result<Applied, TracksError> {
    params.check()?;
    let track = track.into();
    let change = match settings_op(store, track)? {
        Some(before) => {
            let after = Operation {
                params: common::json(&params, "ducking")?,
                ..before.clone()
            };
            Change::Update { before, after }
        }
        None => Change::Insert {
            op: common::manual_on_timeline(
                track,
                OpKind::Ducking,
                0,
                1,
                common::json(&params, "ducking")?,
            ),
        },
    };
    Ok(store.apply("ducking.settings", vec![change])?)
}

/// Adjusts the region whose speech starts at `source_at` in the source, or
/// takes its adjustment away (`None`).
pub fn adjust_region(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    source_at: i64,
    choice: Option<RegionChoice>,
) -> Result<Applied, TracksError> {
    if let Some(RegionChoice::Depth { depth_db }) = choice {
        if !(MIN_DEPTH_DB..=MAX_DEPTH_DB).contains(&depth_db) {
            return Err(TracksError::Invalid("the depth is outside 6 to 30 dB"));
        }
    }
    if source_at < 0 || source_at >= asset.probe.duration.0 {
        return Err(TracksError::Invalid("the moment is outside the video"));
    }
    let existing = store.operations(Some(asset.id))?.into_iter().find(|op| {
        op.kind == OpKind::Ducking
            && matches!(op.anchor, Anchor::Source { at, .. } if at.0 == source_at)
    });
    let change = match (existing, choice) {
        (None, None) => return Ok(store.apply("ducking.region", Vec::new())?),
        (Some(op), None) => Change::Delete { op },
        (Some(before), Some(choice)) => {
            let after = Operation {
                params: common::json(&choice, "ducking")?,
                ..before.clone()
            };
            Change::Update { before, after }
        }
        (None, Some(choice)) => Change::Insert {
            op: Operation {
                id: OpId(0),
                kind: OpKind::Ducking,
                anchor: Anchor::Source {
                    asset_id: asset.id,
                    at: Micros(source_at),
                },
                range: SourceRange::new(Micros(source_at), Micros(source_at + 1)),
                params: common::json(&choice, "ducking")?,
                origin: Origin::Manual,
                state: OpState::Accepted,
                pinned: true,
                confidence: None,
                revision: 0,
            },
        },
    };
    Ok(store.apply("ducking.region", vec![change])?)
}

/// The adjustment of one region of the music of the sequence: held to the
/// speech of a video at an instant of its source, it applies in every clip
/// of that video that keeps the instant (ADR 0029, item 17).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SequenceAdjustment {
    pub asset: AssetId,
    pub source_at: i64,
    pub choice: RegionChoice,
}

#[derive(Serialize, Deserialize)]
struct Region {
    region: SequenceAdjustment,
}

/// The adjustments of the regions of the music of the sequence, among the
/// operations of the sequence.
pub fn sequence_adjustments(
    operations: &[Operation],
) -> Result<Vec<SequenceAdjustment>, TracksError> {
    operations
        .iter()
        .filter(|op| {
            op.kind == OpKind::Ducking
                && op.state == OpState::Accepted
                && matches!(op.anchor, Anchor::Sequence { .. })
                && op.params.get(REGION_KEY).is_some()
        })
        .map(|op| Ok(common::params::<Region>(op, ADJUSTMENT)?.region))
        .collect()
}

/// Adjusts the region of the music of the sequence whose speech starts at
/// `source_at` of `asset`, or takes its adjustment away (`None`). Stored
/// on the sequence, so clearing the sequence takes it away too.
pub fn adjust_sequence_region(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    source_at: i64,
    choice: Option<RegionChoice>,
) -> Result<Applied, TracksError> {
    if let Some(RegionChoice::Depth { depth_db }) = choice {
        if !(MIN_DEPTH_DB..=MAX_DEPTH_DB).contains(&depth_db) {
            return Err(TracksError::Invalid("the depth is outside 6 to 30 dB"));
        }
    }
    if source_at < 0 || source_at >= asset.probe.duration.0 {
        return Err(TracksError::Invalid("the moment is outside the video"));
    }
    let existing = common::sequence_operations(store)?.into_iter().find(|op| {
        op.kind == OpKind::Ducking
            && op.params.get(REGION_KEY).is_some()
            && common::params::<Region>(op, ADJUSTMENT).is_ok_and(|stored| {
                stored.region.asset == asset.id && stored.region.source_at == source_at
            })
    });
    let params = |choice| {
        common::json(
            &Region {
                region: SequenceAdjustment {
                    asset: asset.id,
                    source_at,
                    choice,
                },
            },
            "ducking",
        )
    };
    let change = match (existing, choice) {
        (None, None) => return Ok(store.apply("ducking.sequence_region", Vec::new())?),
        (Some(op), None) => Change::Delete { op },
        (Some(before), Some(choice)) => {
            let after = Operation {
                params: params(choice)?,
                ..before.clone()
            };
            Change::Update { before, after }
        }
        (None, Some(choice)) => Change::Insert {
            op: common::manual_on_timeline(
                Track::Sequence,
                OpKind::Ducking,
                source_at,
                source_at + 1,
                params(choice)?,
            ),
        },
    };
    Ok(store.apply("ducking.sequence_region", vec![change])?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_adjustment_of_the_sequence_is_not_read_as_its_settings() {
        let adjustment = common::manual_on_timeline(
            Track::Sequence,
            OpKind::Ducking,
            4_000_000,
            4_000_001,
            serde_json::json!({ "region": {
                "asset": 3, "source_at": 4_000_000, "choice": { "type": "off" }
            }}),
        );
        let settings_op = common::manual_on_timeline(
            Track::Sequence,
            OpKind::Ducking,
            0,
            1,
            serde_json::json!({
                "enabled": true, "depth_db": 20.0, "attack_ms": 250, "release_ms": 500
            }),
        );
        // The adjustment comes first, as it may in the store.
        let operations = [adjustment, settings_op];
        assert_eq!(settings(&operations).unwrap().depth_db, 20.0);
        assert_eq!(
            sequence_adjustments(&operations).unwrap(),
            [SequenceAdjustment {
                asset: AssetId(3),
                source_at: 4_000_000,
                choice: RegionChoice::Off,
            }]
        );
        // Nor as an adjustment of a video.
        assert!(adjustments(&operations).unwrap().is_empty());
        // Without settings, the defaults.
        assert_eq!(
            settings(&operations[..1]).unwrap(),
            DuckingParams::default()
        );
    }

    fn region(depth_db: f32) -> DuckRegion {
        DuckRegion {
            source_at: 0,
            attack_start: 1_000_000,
            speech_start: 1_250_000,
            speech_end: 3_000_000,
            release_end: 3_500_000,
            depth_db,
            adjusted: false,
        }
    }

    #[test]
    fn the_gain_reaches_the_depth_before_the_speech_and_comes_back_after() {
        let region = region(15.0);
        let low = 10f32.powf(-15.0 / 20.0);
        assert_eq!(region.gain_at(999_999.0), 1.0);
        assert!((region.gain_at(1_250_000.0) - low).abs() < 1e-6);
        assert!((region.gain_at(2_000_000.0) - low).abs() < 1e-6);
        assert!((region.gain_at(3_000_000.0) - low).abs() < 1e-6);
        assert!((region.gain_at(3_499_999.0) - 1.0).abs() < 1e-3);
        assert_eq!(region.gain_at(3_500_000.0), 1.0);
        // Halfway down the attack.
        let middle = region.gain_at(1_125_000.0);
        assert!((middle - (1.0 + low) / 2.0).abs() < 1e-4);
    }

    #[test]
    fn a_region_turned_off_keeps_the_music_up() {
        assert_eq!(region(0.0).gain_at(2_000_000.0), 1.0);
    }

    #[test]
    fn close_stretches_of_speech_make_one_region() {
        let map = TimeMap::identity(Micros(60_000_000));
        let ms = |a: i64, b: i64| SourceRange::new(Micros(a * 1000), Micros(b * 1000));
        // 0.9 s between the first two (less than 250 + 500 + 300 ms), 5 s
        // before the third.
        let speech = [ms(1000, 2000), ms(2900, 4000), ms(9000, 10_000)];
        let found = regions(&map, &speech, &DuckingParams::default(), &[]);
        assert_eq!(found.len(), 2);
        assert_eq!(
            (found[0].speech_start, found[0].speech_end),
            (1_000_000, 4_000_000)
        );
        assert_eq!(found[0].attack_start, 750_000);
        assert_eq!(found[1].release_end, 10_500_000);
    }

    #[test]
    fn the_envelope_follows_the_cuts() {
        let ms = |a: i64, b: i64| SourceRange::new(Micros(a * 1000), Micros(b * 1000));
        let speech = [ms(10_000, 12_000), ms(20_000, 22_000)];
        let params = DuckingParams::default();
        let uncut = TimeMap::identity(Micros(30_000_000));
        // Cutting 2 s before the first speech, and the whole second one.
        let cut = TimeMap::from_cuts(Micros(30_000_000), &[ms(5000, 7000), ms(19_000, 23_000)]);
        let before = regions(&uncut, &speech, &params, &[]);
        let after = regions(&cut, &speech, &params, &[]);
        assert_eq!(before.len(), 2);
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].speech_start, 8_000_000);
        assert_eq!(after[0].source_at, 10_000_000);
        // Where the second speech was, the music is up again.
        assert_eq!(gain_at(&after, 17_500_000.0), 1.0);
    }

    #[test]
    fn an_adjustment_follows_its_speech() {
        let ms = |a: i64, b: i64| SourceRange::new(Micros(a * 1000), Micros(b * 1000));
        let speech = [ms(10_000, 12_000), ms(20_000, 22_000)];
        let adjust = [(20_000_000, RegionChoice::Off)];
        let cut = TimeMap::from_cuts(Micros(30_000_000), &[ms(0, 5000)]);
        let found = regions(&cut, &speech, &DuckingParams::default(), &adjust);
        assert_eq!(found[0].depth_db, DEFAULT_DEPTH_DB);
        assert_eq!(
            (found[1].speech_start, found[1].depth_db),
            (15_000_000, 0.0)
        );
        assert!(found[1].adjusted);
    }

    #[test]
    fn the_cursor_reads_what_the_search_reads() {
        let ms = |a: i64, b: i64| SourceRange::new(Micros(a * 1000), Micros(b * 1000));
        let speech = [ms(1000, 2000), ms(5000, 6000), ms(9000, 9500)];
        let found = regions(
            &TimeMap::identity(Micros(12_000_000)),
            &speech,
            &DuckingParams::default(),
            &[],
        );
        let mut cursor = DuckCursor::new(&found);
        for step in 0..1200 {
            let t = f64::from(step) * 10_000.0;
            assert_eq!(cursor.gain_at(t), gain_at(&found, t));
        }
    }
}
