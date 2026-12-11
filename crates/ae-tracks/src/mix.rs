//! The music of an export, mixed into the bus with its volume, its fades
//! and its ducking (ADR 0019, items 5 and 6).
//!
//! Each piece is decoded by FFmpeg as the mix reaches it, so only the frames
//! of one block are in memory whatever the length of the music. Every gain
//! is computed for the absolute frame of the output, never per block, so
//! the edges between two blocks cannot click.

use std::path::Path;

use ae_media::{StereoStream, STREAM_RATE};

use crate::common::TracksError;
use crate::ducking::{DuckCursor, DuckRegion};
use crate::music::MusicClip;
use crate::reference;

/// Frames a piece may come short of its place before it is an error (0.1 s):
/// the rounding of the decoder, never a missing part of the song.
const SHORT_TOLERANCE: i64 = STREAM_RATE as i64 / 10;

/// Output frame of the instant `us`.
pub fn frame_of(us: i64) -> i64 {
    (i128::from(us) * i128::from(STREAM_RATE) / 1_000_000) as i64
}

fn ease(x: f64) -> f64 {
    0.5 - 0.5 * (std::f64::consts::PI * x.clamp(0.0, 1.0)).cos()
}

/// The gain of the fades of `clip` at `t_us`.
pub fn edge_gain(clip: &MusicClip, t_us: f64) -> f32 {
    let (fade_in, fade_out) = clip.fades_us();
    let from_start = t_us - clip.start_us as f64;
    let to_end = clip.end_us as f64 - t_us;
    let mut gain = 1.0;
    if fade_in > 0 && from_start < fade_in as f64 {
        gain *= ease(from_start / fade_in as f64);
    }
    if fade_out > 0 && to_end < fade_out as f64 {
        gain *= ease(to_end / fade_out as f64);
    }
    gain as f32
}

/// The whole gain of `clip` at `t_us`: volume, fades and, when the piece is
/// ducked, `duck`.
pub fn clip_gain(clip: &MusicClip, t_us: f64, duck: f32) -> f32 {
    let volume = 10f32.powf(clip.params.volume_db / 20.0);
    let duck = if clip.params.ducked { duck } else { 1.0 };
    volume * edge_gain(clip, t_us) * duck
}

struct Playing {
    index: usize,
    stream: StereoStream,
}

/// Adds the music to the blocks of the bus, in order.
pub struct MusicBed<'a> {
    ffmpeg: &'a Path,
    clips: &'a [MusicClip],
    ducking: DuckCursor<'a>,
    next_clip: usize,
    playing: Option<Playing>,
    scratch: Vec<f32>,
}

impl<'a> MusicBed<'a> {
    /// Checks every file first: a missing or changed file stops the export
    /// before anything is encoded, and the error names it.
    pub fn new(
        ffmpeg: &'a Path,
        clips: &'a [MusicClip],
        regions: &'a [DuckRegion],
    ) -> Result<Self, TracksError> {
        for clip in clips {
            reference::check(&clip.params.file)?;
        }
        Ok(Self {
            ffmpeg,
            clips,
            ducking: DuckCursor::new(regions),
            next_clip: 0,
            playing: None,
            scratch: Vec::new(),
        })
    }

    /// Adds the music of the frames from `first_frame` on to `window`
    /// (interleaved stereo). Calls go forward in time, block after block.
    pub fn add(&mut self, first_frame: i64, window: &mut [f32]) -> Result<(), TracksError> {
        let end = first_frame + (window.len() / 2) as i64;
        let mut at = first_frame;
        while at < end {
            if self.playing.is_none() {
                while self
                    .clips
                    .get(self.next_clip)
                    .is_some_and(|clip| frame_of(clip.end_us) <= at)
                {
                    self.next_clip += 1;
                }
                let Some(clip) = self.clips.get(self.next_clip) else {
                    return Ok(());
                };
                let clip_start = frame_of(clip.start_us);
                if clip_start >= end {
                    return Ok(());
                }
                let begin = clip_start.max(at);
                let skip_us =
                    (i128::from(begin - clip_start) * 1_000_000 / i128::from(STREAM_RATE)) as i64;
                let stream = StereoStream::open(
                    self.ffmpeg,
                    Path::new(&clip.params.file.path),
                    clip.params.trim_us + skip_us,
                    clip.end_us - clip.start_us - skip_us,
                )?;
                self.playing = Some(Playing {
                    index: self.next_clip,
                    stream,
                });
                self.next_clip += 1;
                at = begin;
            }
            let Some(playing) = self.playing.as_mut() else {
                break;
            };
            let clip = &self.clips[playing.index];
            let clip_end = frame_of(clip.end_us);
            let upto = clip_end.min(end);
            let count = (upto - at).max(0) as usize;
            self.scratch.resize(count * 2, 0.0);
            let mut got = 0;
            while got < count {
                let read = playing
                    .stream
                    .read_frames(&mut self.scratch[got * 2..count * 2])?;
                if read == 0 {
                    break;
                }
                got += read;
            }
            if got < count {
                let never = clip_end - (at + got as i64);
                if never > SHORT_TOLERANCE {
                    if let Some(playing) = self.playing.take() {
                        playing.stream.finish()?;
                    }
                    return Err(TracksError::ShortMusic(clip.params.file.path.clone()));
                }
                self.scratch[got * 2..count * 2].fill(0.0);
            }
            let offset = ((at - first_frame) * 2) as usize;
            for (index, pair) in self.scratch[..count * 2].chunks_exact(2).enumerate() {
                let frame = at + index as i64;
                let t_us = frame as f64 * 1e6 / f64::from(STREAM_RATE);
                let duck = if clip.params.ducked {
                    self.ducking.gain_at(t_us)
                } else {
                    1.0
                };
                let gain = clip_gain(clip, t_us, duck);
                window[offset + index * 2] += pair[0] * gain;
                window[offset + index * 2 + 1] += pair[1] * gain;
            }
            at = upto;
            if at >= clip_end {
                if let Some(playing) = self.playing.take() {
                    playing.stream.finish()?;
                }
            }
        }
        Ok(())
    }
}
