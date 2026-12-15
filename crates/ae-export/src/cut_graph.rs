//! Builds the FFmpeg filter graph that removes cuts from one source
//! (docs/adr/0008-exportacao-com-cortes.md).

use std::fmt::Write;

use ae_core::time::FrameRate;
use thiserror::Error;

/// Output pad carrying the cut video.
pub const VIDEO_LABEL: &str = "vout";
/// Output pad carrying the cut audio.
pub const AUDIO_LABEL: &str = "aout";

/// Frames `[start, end)` of the source that are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRange {
    pub start: i64,
    pub end: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum CutGraphError {
    #[error("there is nothing to keep")]
    Empty,
    #[error("range {index} is empty or starts before frame zero")]
    InvalidRange { index: usize },
    #[error("range {index} overlaps or precedes the range before it")]
    NotSorted { index: usize },
    #[error("sample rate must be greater than zero")]
    InvalidSampleRate,
    #[error("the timeline is too long to be addressed in samples")]
    TooLong,
}

/// A filter graph and the exact size of what it produces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutGraph {
    /// Text for FFmpeg's `-/filter_complex <file>`. Reads `[0:v]` and `[0:a]`,
    /// writes [`VIDEO_LABEL`] and [`AUDIO_LABEL`].
    pub filter: String,
    pub total_frames: i64,
    pub total_samples: i64,
    /// Output sample index where each kept range begins, except the first:
    /// the positions of the joins.
    pub joins: Vec<i64>,
}

/// Sample index of the start of `frame`, rounded to the nearest sample.
fn frame_to_sample(frame: i64, rate: FrameRate, sample_rate: u32) -> Result<i64, CutGraphError> {
    let rate = rate.as_rational();
    let numerator = i128::from(frame) * i128::from(sample_rate) * i128::from(rate.den());
    let denominator = i128::from(rate.num());
    let rounded = (2 * numerator + denominator).div_euclid(2 * denominator);
    i64::try_from(rounded).map_err(|_| CutGraphError::TooLong)
}

/// Where the graph reads from and what is applied before the cuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphSources<'a> {
    /// Input pad of the picture, without brackets: `0:v` or `0:3`; `None`
    /// gives a graph without picture (to measure the sound alone).
    pub video_pad: Option<&'a str>,
    /// Filters applied to the picture before it is cut (scaling, tone
    /// mapping), as a comma-separated chain; may be empty.
    pub video_filters: &'a str,
    /// Filters applied to the picture after its frame rate is made constant
    /// and before it is cut, in source time with the first frame at zero
    /// (the reframing window, which moves with the source); may be empty.
    pub video_source_filters: &'a str,
    /// Input pad of the sound; `None` gives a graph without audio.
    pub audio_pad: Option<&'a str>,
    /// Filters applied to the sound before it is cut, while its time is
    /// still that of the source; may be empty.
    pub audio_filters: &'a str,
    /// Filters applied to the sound after the cuts, in output time (the
    /// voice chain, the normalisation); may be empty.
    pub audio_post_filters: &'a str,
    /// A second sound in output time added after `audio_post_filters` (the
    /// effects bus), and the filters applied to the sum.
    pub audio_mix: Option<AudioMix<'a>>,
}

/// A sound added to the cut sound, already in output time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioMix<'a> {
    /// Input pad, without brackets: `3:a`.
    pub pad: &'a str,
    /// Filters applied to the sum; may be empty.
    pub after: &'a str,
}

impl Default for GraphSources<'_> {
    fn default() -> Self {
        Self {
            video_pad: Some("0:v"),
            video_filters: "",
            video_source_filters: "",
            audio_pad: Some("0:a"),
            audio_filters: "",
            audio_post_filters: "",
            audio_mix: None,
        }
    }
}

/// Builds the graph that keeps only `keep` from the first picture and sound
/// of a source. See [`build_cut_graph_from`].
pub fn build_cut_graph(
    keep: &[FrameRange],
    rate: FrameRate,
    sample_rate: u32,
    fade_samples: u32,
) -> Result<CutGraph, CutGraphError> {
    build_cut_graph_from(
        keep,
        rate,
        sample_rate,
        fade_samples,
        &GraphSources::default(),
    )
}

/// Builds the graph that keeps only `keep` from a source with constant frame
/// rate `rate`.
///
/// Video is cut on frame boundaries. Audio is cut at the sample nearest to
/// each boundary, with every piece sized from its position in the *output*
/// timeline, so rounding never accumulates: the audio is exactly as long as
/// the video however many cuts there are. Each piece fades in and out over
/// `fade_samples` so a join never produces a click.
pub fn build_cut_graph_from(
    keep: &[FrameRange],
    rate: FrameRate,
    sample_rate: u32,
    fade_samples: u32,
    sources: &GraphSources<'_>,
) -> Result<CutGraph, CutGraphError> {
    if keep.is_empty() {
        return Err(CutGraphError::Empty);
    }
    if sample_rate == 0 {
        return Err(CutGraphError::InvalidSampleRate);
    }
    let mut previous_end = 0;
    for (index, range) in keep.iter().enumerate() {
        if range.start < 0 || range.end <= range.start {
            return Err(CutGraphError::InvalidRange { index });
        }
        if range.start < previous_end {
            return Err(CutGraphError::NotSorted { index });
        }
        previous_end = range.end;
    }

    let fps = rate.as_rational();
    let (fps_num, fps_den) = (fps.num(), fps.den());
    let mut filter = String::new();
    // `write!` to a String cannot fail; the results are ignored on purpose.

    // Video: normalise to the constant frame rate starting at zero, then one
    // `trim` per kept range. A single `select` expression would be simpler,
    // but FFmpeg's expression parser rejects a few hundred terms.
    if let Some(video_pad) = sources.video_pad {
        let video_filters = if sources.video_filters.is_empty() {
            String::new()
        } else {
            format!("{},", sources.video_filters)
        };
        let source_filters = if sources.video_source_filters.is_empty() {
            String::new()
        } else {
            format!("{},", sources.video_source_filters)
        };
        let _ = write!(
            filter,
            "[{}]{video_filters}fps={fps_num}/{fps_den}:start_time=0,{source_filters}split={}",
            video_pad,
            keep.len()
        );
        for index in 0..keep.len() {
            let _ = write!(filter, "[v{index}]");
        }
        filter.push_str(";\n");
        for (index, range) in keep.iter().enumerate() {
            let _ = writeln!(
                filter,
                "[v{index}]trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS[t{index}];",
                range.start, range.end
            );
        }
        for index in 0..keep.len() {
            let _ = write!(filter, "[t{index}]");
        }
        // `concat` gives the frames times in microseconds, rounded: frame 43
        // at 30 fps comes out at 1.433333 s, before 43/30 s, and `overlay`
        // then lays the subtitle frame 42 over it. Back on the frame grid,
        // the picture and every input at the output rate pair up exactly.
        let _ = write!(
            filter,
            "concat=n={}:v=1:a=0,settb={fps_den}/{fps_num},setpts=N[{VIDEO_LABEL}]",
            keep.len()
        );
    }
    // Audio: one sample-accurate timeline starting at zero, split per piece.
    if let Some(audio_pad) = sources.audio_pad {
        if sources.video_pad.is_some() {
            filter.push_str(";\n");
        }
        let audio_filters = if sources.audio_filters.is_empty() {
            String::new()
        } else {
            format!(",{}", sources.audio_filters)
        };
        let _ = write!(
            filter,
            "[{audio_pad}]aresample={sample_rate}:async=1:first_pts=0{audio_filters},asplit={}",
            keep.len()
        );
        for index in 0..keep.len() {
            let _ = write!(filter, "[a{index}]");
        }
        filter.push_str(";\n");
    } else {
        filter.push('\n');
    }

    let mut joins = Vec::with_capacity(keep.len() - 1);
    let mut out_frame = 0i64;
    for (index, range) in keep.iter().enumerate() {
        let out_start = frame_to_sample(out_frame, rate, sample_rate)?;
        out_frame = out_frame
            .checked_add(range.end - range.start)
            .ok_or(CutGraphError::TooLong)?;
        let length = frame_to_sample(out_frame, rate, sample_rate)? - out_start;
        let source_start = frame_to_sample(range.start, rate, sample_rate)?;
        let source_end = source_start
            .checked_add(length)
            .ok_or(CutGraphError::TooLong)?;
        if index > 0 {
            joins.push(out_start);
        }

        if sources.audio_pad.is_none() {
            continue;
        }
        let _ = write!(
            filter,
            "[a{index}]atrim=start_pts={source_start}:end_pts={source_end},asetpts=N/SR/TB"
        );
        let fade = i64::from(fade_samples).min(length / 2);
        if fade > 0 {
            let _ = write!(
                filter,
                ",afade=t=in:ss=0:ns={fade},afade=t=out:ss={}:ns={fade}",
                length - fade
            );
        }
        let _ = writeln!(filter, "[s{index}];");
    }

    if sources.audio_pad.is_some() {
        for index in 0..keep.len() {
            let _ = write!(filter, "[s{index}]");
        }
        let post = if sources.audio_post_filters.is_empty() {
            String::new()
        } else {
            format!(",{}", sources.audio_post_filters)
        };
        match sources.audio_mix {
            None => {
                let _ = writeln!(
                    filter,
                    "concat=n={}:v=0:a=1{post}[{AUDIO_LABEL}]",
                    keep.len()
                );
            }
            Some(mix) => {
                let after = if mix.after.is_empty() {
                    String::new()
                } else {
                    format!(",{}", mix.after)
                };
                // `normalize=0`: the sum, not an average; `duration=first`:
                // as long as the cut sound.
                let _ = writeln!(
                    filter,
                    "concat=n={}:v=0:a=1{post}[amain];\n[amain][{}]amix=inputs=2:duration=first:normalize=0{after}[{AUDIO_LABEL}]",
                    keep.len(),
                    mix.pad
                );
            }
        }
    }

    let total_samples = frame_to_sample(out_frame, rate, sample_rate)?;
    Ok(CutGraph {
        filter,
        total_frames: out_frame,
        total_samples,
        joins,
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn rate(num: i64, den: i64) -> FrameRate {
        FrameRate::new(num, den).unwrap()
    }

    #[test]
    fn builds_the_expected_graph() {
        let keep = [
            FrameRange { start: 0, end: 30 },
            FrameRange { start: 60, end: 75 },
        ];
        let graph = build_cut_graph(&keep, rate(30, 1), 48_000, 240).unwrap();
        let expected = "\
[0:v]fps=30/1:start_time=0,split=2[v0][v1];
[v0]trim=start_frame=0:end_frame=30,setpts=PTS-STARTPTS[t0];
[v1]trim=start_frame=60:end_frame=75,setpts=PTS-STARTPTS[t1];
[t0][t1]concat=n=2:v=1:a=0,settb=1/30,setpts=N[vout];
[0:a]aresample=48000:async=1:first_pts=0,asplit=2[a0][a1];
[a0]atrim=start_pts=0:end_pts=48000,asetpts=N/SR/TB,afade=t=in:ss=0:ns=240,afade=t=out:ss=47760:ns=240[s0];
[a1]atrim=start_pts=96000:end_pts=120000,asetpts=N/SR/TB,afade=t=in:ss=0:ns=240,afade=t=out:ss=23760:ns=240[s1];
[s0][s1]concat=n=2:v=0:a=1[aout]
";
        assert_eq!(graph.filter, expected);
        assert_eq!(graph.total_frames, 45);
        assert_eq!(graph.total_samples, 72_000);
        assert_eq!(graph.joins, vec![48_000]);
    }

    #[test]
    fn fade_never_exceeds_half_a_piece() {
        // One NTSC frame is 1601.6 samples, cut as 1602.
        let keep = [FrameRange { start: 10, end: 11 }];
        let graph = build_cut_graph(&keep, rate(30_000, 1_001), 48_000, 48_000).unwrap();
        assert!(graph
            .filter
            .contains("afade=t=in:ss=0:ns=801,afade=t=out:ss=801:ns=801"));
    }

    #[test]
    fn zero_fade_adds_no_fade_filter() {
        let keep = [FrameRange { start: 0, end: 10 }];
        let graph = build_cut_graph(&keep, rate(25, 1), 48_000, 0).unwrap();
        assert!(!graph.filter.contains("afade"));
    }

    #[test]
    fn rejects_invalid_input() {
        let fps = rate(30, 1);
        let range = |start, end| FrameRange { start, end };
        assert_eq!(
            build_cut_graph(&[], fps, 48_000, 0),
            Err(CutGraphError::Empty)
        );
        assert_eq!(
            build_cut_graph(&[range(5, 5)], fps, 48_000, 0),
            Err(CutGraphError::InvalidRange { index: 0 })
        );
        assert_eq!(
            build_cut_graph(&[range(-1, 5)], fps, 48_000, 0),
            Err(CutGraphError::InvalidRange { index: 0 })
        );
        assert_eq!(
            build_cut_graph(&[range(0, 10), range(9, 20)], fps, 48_000, 0),
            Err(CutGraphError::NotSorted { index: 1 })
        );
        assert_eq!(
            build_cut_graph(&[range(0, 10)], fps, 0, 0),
            Err(CutGraphError::InvalidSampleRate)
        );
    }

    fn ranges() -> impl Strategy<Value = Vec<FrameRange>> {
        prop::collection::vec((0i64..50, 1i64..200), 1..300).prop_map(|steps| {
            let mut position = 0;
            steps
                .into_iter()
                .map(|(gap, length)| {
                    let start = position + gap;
                    position = start + length;
                    FrameRange {
                        start,
                        end: position,
                    }
                })
                .collect()
        })
    }

    proptest! {
        /// However many cuts there are, the audio is as long as the video to
        /// within the half sample lost by rounding once.
        #[test]
        fn audio_length_does_not_drift(
            keep in ranges(),
            fps in prop_oneof![Just((30_000i64, 1_001i64)), Just((25, 1)), Just((60, 1)), Just((24_000, 1_001))],
            sample_rate in prop_oneof![Just(44_100u32), Just(48_000)],
        ) {
            let rate = rate(fps.0, fps.1);
            let graph = build_cut_graph(&keep, rate, sample_rate, 240).unwrap();
            let frames: i64 = keep.iter().map(|range| range.end - range.start).sum();
            prop_assert_eq!(graph.total_frames, frames);
            prop_assert_eq!(graph.total_samples, frame_to_sample(frames, rate, sample_rate).unwrap());
            prop_assert_eq!(graph.joins.len(), keep.len() - 1);
            prop_assert!(graph.joins.windows(2).all(|pair| pair[0] < pair[1]));
        }
    }
}
