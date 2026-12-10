//! Which audio track carries the voice (docs/ESPECIFICACAO.md section 8):
//! the one where the detector finds the most speech.

use std::path::Path;

use ae_core::ops::SourceRange;
use ae_core::time::Micros;
use ae_tasks::CancelToken;

use ae_core::analysis::AnalysisKind;

use crate::run::{
    jobs, load_voice_activity, run, AnalysisError, Picture, Sources, Subject, Versions,
};
use crate::vad::VadParams;

/// How much speech each track has, and the track with the most. Ties go to
/// the first track, which is where cameras and recorders put the voice.
pub fn most_speech(totals: &[(u32, Micros)]) -> Option<u32> {
    totals
        .iter()
        .fold(
            None,
            |best: Option<(u32, Micros)>, &(track, total)| match best {
                Some((_, most)) if most >= total => best,
                _ => Some((track, total)),
            },
        )
        .map(|(track, _)| track)
}

fn total(ranges: &[SourceRange]) -> Micros {
    Micros(ranges.iter().map(|range| range.duration().0).sum())
}

/// Speech found on each of `tracks` audio tracks of a media file. The voice
/// detection of each track goes to the cache like any analysis, so the
/// track chosen has its detection ready and the others are not run again.
pub fn speech_per_track(
    cache_root: &Path,
    fast_hash: &str,
    tracks: u32,
    sources: &Sources<'_>,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(f32),
) -> Result<Vec<(u32, Micros)>, AnalysisError> {
    let mut totals = Vec::new();
    for track in 0..tracks {
        let subject = Subject {
            fast_hash,
            voice_track: Some(track),
            has_video: false,
            picture: Picture::Original,
        };
        let vad: Vec<_> = jobs(cache_root, &subject, &Versions::default())
            .into_iter()
            .filter(|job| job.kind == AnalysisKind::Vad)
            .collect();
        let pending: Vec<_> = vad.iter().filter(|job| !job.is_cached()).cloned().collect();
        let share = 1.0 / tracks.max(1) as f32;
        let base = track as f32 * share;
        run(&pending, &subject, sources, cancel, |fraction, _| {
            on_progress(base + fraction * share);
        })?;
        let Some(job) = vad.first() else {
            continue;
        };
        let speech = load_voice_activity(&job.path)?.speech_ranges(&VadParams::default());
        totals.push((track, total(&speech)));
    }
    on_progress(1.0);
    Ok(totals)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(seconds: i64) -> Micros {
        Micros::from_secs(seconds)
    }

    #[test]
    fn the_track_with_the_most_speech_wins_and_ties_go_to_the_first() {
        assert_eq!(most_speech(&[(0, s(3)), (1, s(40)), (2, s(12))]), Some(1));
        assert_eq!(most_speech(&[(0, s(10)), (1, s(10))]), Some(0));
        // No speech anywhere: the first track, as before.
        assert_eq!(most_speech(&[(0, s(0)), (1, s(0))]), Some(0));
        assert_eq!(most_speech(&[]), None);
    }
}
