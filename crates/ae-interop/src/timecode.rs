//! SMPTE timecode of a frame number. The interchange files always write it
//! without drop frame (ADR 0022, item 4); a drop-frame start timecode of a
//! source is read, so that its frame number is right.

use ae_core::time::FrameRate;

use crate::InteropError;

/// Frames in one "second" of timecode: the rate rounded to a whole number
/// (30 at 29.97, 24 at 23.976).
pub fn timecode_base(rate: FrameRate) -> i64 {
    let rate = rate.as_rational();
    (rate.num() + rate.den() / 2) / rate.den()
}

/// True for the NTSC rates (a whole rate times 1000/1001), which the xmeml
/// marks with `<ntsc>TRUE</ntsc>`.
pub fn is_ntsc(rate: FrameRate) -> bool {
    rate.as_rational().den() == 1001
}

/// The non-drop-frame timecode of frame `frame`, `HH:MM:SS:FF`. Hours wrap
/// at 24, as a timecode does.
pub fn frames_to_timecode(frame: i64, rate: FrameRate) -> String {
    let base = timecode_base(rate).max(1);
    let frame = frame.max(0);
    let (seconds, frames) = (frame / base, frame % base);
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    let (hours, minutes) = (minutes / 60, minutes % 60);
    format!("{:02}:{minutes:02}:{seconds:02}:{frames:02}", hours % 24)
}

/// The frame number of timecode `text` at `rate`. A `;`, `.` or `,` before
/// the frames marks drop frame, which skips frame numbers 0 and 1 (0 to 3 at
/// 60) of every minute that is not a multiple of ten.
pub fn timecode_to_frames(text: &str, rate: FrameRate) -> Result<i64, InteropError> {
    let wrong = || InteropError::Timecode(text.to_owned());
    let text = text.trim();
    let drop_frame = text.contains([';', '.', ',']);
    let parts: Vec<i64> = text
        .split([':', ';', '.', ','])
        .map(|part| part.parse::<i64>().map_err(|_| wrong()))
        .collect::<Result<_, _>>()?;
    let [hours, minutes, seconds, frames] = parts[..] else {
        return Err(wrong());
    };
    let base = timecode_base(rate);
    let in_range = (0..60).contains(&minutes) && (0..60).contains(&seconds) && hours >= 0;
    if !in_range || !(0..base).contains(&frames) {
        return Err(wrong());
    }
    let nominal = ((hours * 60 + minutes) * 60 + seconds) * base + frames;
    if !drop_frame {
        return Ok(nominal);
    }
    let dropped_per_minute = match base {
        30 => 2,
        60 => 4,
        _ => return Err(wrong()),
    };
    let total_minutes = hours * 60 + minutes;
    if minutes % 10 != 0 && seconds == 0 && frames < dropped_per_minute {
        // These labels do not exist in drop frame.
        return Err(wrong());
    }
    Ok(nominal - dropped_per_minute * (total_minutes - total_minutes / 10))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate(num: i64, den: i64) -> FrameRate {
        FrameRate::new(num, den).unwrap()
    }

    #[test]
    fn the_base_is_the_rounded_rate() {
        assert_eq!(timecode_base(rate(30000, 1001)), 30);
        assert_eq!(timecode_base(rate(24000, 1001)), 24);
        assert_eq!(timecode_base(rate(25, 1)), 25);
        assert_eq!(timecode_base(rate(60, 1)), 60);
        assert!(is_ntsc(rate(30000, 1001)));
        assert!(!is_ntsc(rate(30, 1)));
    }

    #[test]
    fn non_drop_frame_round_trips() {
        for (num, den) in [
            (24, 1),
            (25, 1),
            (30, 1),
            (60, 1),
            (30000, 1001),
            (24000, 1001),
        ] {
            let rate = rate(num, den);
            for frame in [0, 1, 29, 30, 1799, 1800, 107_892, 2_000_000] {
                let text = frames_to_timecode(frame, rate);
                assert_eq!(
                    timecode_to_frames(&text, rate),
                    Ok(frame),
                    "{text} at {num}/{den}"
                );
            }
        }
        assert_eq!(
            frames_to_timecode(30 * 3600 + 31, rate(30, 1)),
            "01:00:01:01"
        );
    }

    #[test]
    fn drop_frame_skips_two_labels_a_minute() {
        let ntsc = rate(30000, 1001);
        assert_eq!(timecode_to_frames("00:00:59;29", ntsc), Ok(1799));
        assert_eq!(timecode_to_frames("00:01:00;02", ntsc), Ok(1800));
        assert_eq!(timecode_to_frames("00:10:00;00", ntsc), Ok(17_982));
        assert_eq!(timecode_to_frames("01:00:00;00", ntsc), Ok(107_892));
        assert!(timecode_to_frames("00:01:00;00", ntsc).is_err());
    }

    #[test]
    fn broken_timecodes_are_refused() {
        let rate = rate(25, 1);
        for text in [
            "",
            "1:2:3",
            "00:00:00:25",
            "00:60:00:00",
            "aa:00:00:00",
            "00:00:00;00",
        ] {
            assert!(timecode_to_frames(text, rate).is_err(), "{text}");
        }
    }
}
