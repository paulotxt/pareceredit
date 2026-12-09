//! Thumbnail sprite for the timeline: one JPEG with a grid of small frames
//! taken at a fixed interval.

use std::ffi::OsString;
use std::path::Path;

use ae_core::time::Micros;
use ae_tasks::CancelToken;

use crate::atomic::write_atomically;
use crate::error::MediaError;
use crate::ffmpeg::RunningFfmpeg;

/// Part of the cache key: bump when the sprite layout changes.
pub const THUMBNAILS_VERSION: u32 = 1;

const TILE_HEIGHT: u32 = 90;
const COLUMNS: u32 = 10;
/// Shortest interval between thumbnails.
const MIN_INTERVAL: Micros = Micros(2_000_000);
/// Most thumbnails in one sprite: keeps the image well under JPEG's size limit.
const MAX_TILES: i64 = 600;

/// Layout of a sprite. Tile `n` (row-major, from zero) shows the frame at
/// `n * interval`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpriteLayout {
    pub columns: u32,
    pub rows: u32,
    pub tile_width: u32,
    pub tile_height: u32,
    pub interval: Micros,
    pub count: u32,
}

/// Layout for a video of `duration` whose picture is `width` x `height`.
pub fn plan_sprite(duration: Micros, width: u32, height: u32) -> Option<SpriteLayout> {
    if duration.0 <= 0 || width == 0 || height == 0 {
        return None;
    }
    let interval = Micros(MIN_INTERVAL.0.max(duration.0.div_euclid(MAX_TILES) + 1));
    // One tile per started interval.
    let count = u32::try_from((duration.0 - 1).div_euclid(interval.0) + 1).ok()?;
    let scaled = u64::from(width) * u64::from(TILE_HEIGHT) / u64::from(height);
    let tile_width = (u32::try_from(scaled).ok()?.max(2) / 2) * 2;
    Some(SpriteLayout {
        columns: COLUMNS,
        rows: count.div_ceil(COLUMNS),
        tile_width,
        tile_height: TILE_HEIGHT,
        interval,
        count,
    })
}

/// Writes the sprite of `input` to `output` (a JPEG), atomically.
///
/// `input` should be the proxy: it is already upright, SDR and quick to decode.
pub fn generate_sprite(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    layout: &SpriteLayout,
    cancel: &CancelToken,
) -> Result<(), MediaError> {
    let filter = format!(
        "fps=1000000/{}:round=up:start_time=0,scale={}:{},tile={}x{}",
        layout.interval.0, layout.tile_width, layout.tile_height, layout.columns, layout.rows
    );
    write_atomically(output, |part| {
        let mut args: Vec<OsString> = vec!["-y".into(), "-i".into(), input.into()];
        args.extend(
            [
                "-an",
                "-vf",
                &filter,
                "-frames:v",
                "1",
                "-q:v",
                "4",
                "-f",
                "mjpeg",
            ]
            .map(OsString::from),
        );
        args.push(part.into());
        RunningFfmpeg::spawn(ffmpeg, args)?.wait(cancel, |_| {})
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_videos_get_a_thumbnail_every_two_seconds() {
        let layout = plan_sprite(Micros(44_333_333), 1280, 720).unwrap();
        assert_eq!(layout.interval, Micros(2_000_000));
        assert_eq!(layout.count, 23);
        assert_eq!((layout.columns, layout.rows), (10, 3));
        assert_eq!((layout.tile_width, layout.tile_height), (160, 90));
        // Exactly two seconds: a single tile.
        assert_eq!(plan_sprite(Micros(2_000_000), 1280, 720).unwrap().count, 1);
        assert_eq!(plan_sprite(Micros(2_000_001), 1280, 720).unwrap().count, 2);
    }

    #[test]
    fn long_videos_are_capped() {
        let two_hours = Micros::from_secs(7_200);
        let layout = plan_sprite(two_hours, 404, 720).unwrap();
        assert!(layout.count <= 600, "{layout:?}");
        assert!(layout.interval > Micros::from_secs(12));
        assert_eq!(layout.tile_width, 50);
        assert!(layout.rows * layout.tile_height < 65_535);
    }

    #[test]
    fn nothing_to_show_means_no_sprite() {
        assert_eq!(plan_sprite(Micros::ZERO, 1280, 720), None);
        assert_eq!(plan_sprite(Micros(1), 0, 720), None);
    }
}
