//! Cutting a transcript into subtitle blocks, in Brazilian Portuguese
//! (docs/ESPECIFICACAO.md section 9.4).
//!
//! The words arrive in output time (after the cuts). Blocks end at sentence
//! ends, long pauses and cuts, and when a limit is reached: characters per
//! line and lines (traditional) or words (dynamic), and the longest duration.
//! A block or a line never ends on an article, preposition or conjunction:
//! that word moves on with the word it introduces. When that cannot be done
//! without breaking a character limit (a run of such words longer than a
//! line), the character limit wins.

use std::ops::Range;

use crate::caption::{Caption, CaptionWord};
use crate::template::Segmentation;

/// A pause at least this long between two words ends the block.
const PAUSE_BREAK_US: i64 = 700_000;

/// One word to place, in output time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentWord {
    pub text: String,
    pub start_us: i64,
    pub end_us: i64,
    /// A cut lies between this word and the previous one: the picture jumps
    /// there, so a block must start here.
    pub after_cut: bool,
}

/// One block: which words it holds, how they are split into lines, and when
/// it is on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub words: Range<usize>,
    pub lines: Vec<Range<usize>>,
    pub start_us: i64,
    pub end_us: i64,
}

impl Segment {
    /// The block as the renderer takes it.
    pub fn caption(&self, words: &[SegmentWord]) -> Caption {
        Caption {
            start_us: self.start_us,
            end_us: self.end_us,
            lines: self
                .lines
                .iter()
                .map(|line| {
                    words[line.clone()]
                        .iter()
                        .map(|word| CaptionWord {
                            text: word.text.clone(),
                            start_us: word.start_us,
                            end_us: word.end_us,
                        })
                        .collect()
                })
                .collect(),
            style: None,
        }
    }
}

/// Articles, prepositions (with their contractions) and conjunctions that
/// must stay with the word after them.
const FUNCTION_WORDS: &[&str] = &[
    "o", "a", "os", "as", "um", "uma", "uns", "umas", "de", "do", "da", "dos", "das", "em", "no",
    "na", "nos", "nas", "num", "numa", "nuns", "numas", "ao", "aos", "à", "às", "por", "pelo",
    "pela", "pelos", "pelas", "para", "pra", "pro", "pras", "pros", "com", "sem", "sob", "sobre",
    "entre", "até", "desde", "após", "contra", "perante", "dum", "duma", "e", "ou", "mas", "que",
    "se", "nem", "porque", "pois", "como", "quando", "onde", "lhe", "me", "te",
];

/// Whether `text` must not end a line or a block. A word followed by
/// punctuation ("de," or "que?") already closes its phrase.
pub fn is_function_word(text: &str) -> bool {
    let lower = text.to_lowercase();
    FUNCTION_WORDS.contains(&lower.as_str())
}

fn ends_sentence(text: &str) -> bool {
    text.ends_with(['.', '!', '?', '…'])
}

fn chars(words: &[SegmentWord]) -> usize {
    let letters: usize = words.iter().map(|word| word.text.chars().count()).sum();
    letters + words.len().saturating_sub(1)
}

struct Limits {
    chars_per_line: usize,
    lines: usize,
    max_words: usize,
    chars_per_second: Option<f32>,
    min_us: i64,
    max_us: i64,
}

impl Limits {
    fn of(segmentation: &Segmentation) -> Self {
        match *segmentation {
            Segmentation::Traditional {
                max_chars_per_line,
                max_lines,
                max_chars_per_second,
                min_duration_ms,
                max_duration_ms,
            } => Self {
                chars_per_line: max_chars_per_line as usize,
                lines: max_lines as usize,
                max_words: usize::MAX,
                chars_per_second: Some(max_chars_per_second),
                min_us: i64::from(min_duration_ms) * 1000,
                max_us: i64::from(max_duration_ms) * 1000,
            },
            Segmentation::Dynamic {
                max_words,
                max_chars_per_line,
                min_duration_ms,
                max_duration_ms,
            } => Self {
                chars_per_line: max_chars_per_line as usize,
                lines: 1,
                max_words: max_words as usize,
                chars_per_second: None,
                min_us: i64::from(min_duration_ms) * 1000,
                max_us: i64::from(max_duration_ms) * 1000,
            },
        }
    }
}

/// A split of a block into lines.
struct Lines {
    ranges: Vec<Range<usize>>,
    /// Some line other than the last ends on a function word.
    dangling: bool,
    /// Characters of the longest line minus those of the shortest.
    imbalance: usize,
}

/// Splits `words` into at most `lines` lines of the limit, or `None` when
/// they do not fit. Prefers splits where no line ends on a function word,
/// then balanced lines.
fn split_lines(
    words: &[SegmentWord],
    offset: usize,
    limits: &Limits,
    lines: usize,
) -> Option<Lines> {
    let whole = chars(words);
    if whole <= limits.chars_per_line {
        return Some(Lines {
            ranges: std::iter::once(offset..offset + words.len()).collect(),
            dangling: false,
            imbalance: 0,
        });
    }
    if lines < 2 {
        return None;
    }
    let mut best: Option<Lines> = None;
    for at in 1..words.len() {
        let (top, bottom) = words.split_at(at);
        let top_chars = chars(top);
        if top_chars > limits.chars_per_line {
            break;
        }
        let Some(rest) = split_lines(bottom, offset + at, limits, lines - 1) else {
            continue;
        };
        let line_chars = std::iter::once(top_chars).chain(
            rest.ranges
                .iter()
                .map(|range| chars(&words[range.start - offset..range.end - offset])),
        );
        let (longest, shortest) =
            line_chars.fold((0, usize::MAX), |(max, min), n| (max.max(n), min.min(n)));
        let candidate = Lines {
            dangling: rest.dangling || top.last().is_some_and(|word| is_function_word(&word.text)),
            imbalance: longest - shortest,
            ranges: std::iter::once(offset..offset + at)
                .chain(rest.ranges)
                .collect(),
        };
        let better = best.as_ref().is_none_or(|current| {
            (candidate.dangling, candidate.imbalance) < (current.dangling, current.imbalance)
        });
        if better {
            best = Some(candidate);
        }
    }
    best
}

/// Whether `block` can be one segment.
fn fits(block: &[SegmentWord], offset: usize, limits: &Limits) -> bool {
    let (Some(first), Some(last)) = (block.first(), block.last()) else {
        return false;
    };
    block.len() <= limits.max_words
        && last.end_us - first.start_us <= limits.max_us
        && split_lines(block, offset, limits, limits.lines).is_some()
}

/// Whether something other than a limit separates word `end - 1` from word
/// `end`: a sentence end, a cut, a long pause or the end of the words.
fn forced_break(words: &[SegmentWord], end: usize) -> bool {
    match (words.get(end - 1), words.get(end)) {
        (Some(previous), Some(next)) => {
            ends_sentence(&previous.text)
                || next.after_cut
                || next.start_us - previous.end_us >= PAUSE_BREAK_US
        }
        _ => true,
    }
}

/// Cuts `words` (in output time, in order) into blocks.
pub fn segment(words: &[SegmentWord], segmentation: &Segmentation) -> Vec<Segment> {
    let limits = Limits::of(segmentation);
    let mut segments: Vec<Segment> = Vec::new();
    let mut start = 0;
    while start < words.len() {
        // Grow the block while the next word fits and nothing forces a break.
        let mut longest = start + 1;
        while !forced_break(words, longest) && fits(&words[start..=longest], start, &limits) {
            longest += 1;
        }
        // Then take the longest block that does not end on a function word
        // (unless something else ends it there) and whose lines do not
        // either. Failing that, one that at least does not end on one; and
        // failing that (a run of function words longer than the limits),
        // the limit wins.
        let ends_clean = |end: usize| {
            (end == longest && forced_break(words, end)) || !is_function_word(&words[end - 1].text)
        };
        let lines_clean = |end: usize| {
            split_lines(&words[start..end], start, &limits, limits.lines)
                .is_some_and(|lines| !lines.dangling)
        };
        let end = (start + 1..=longest)
            .rev()
            .find(|&end| ends_clean(end) && lines_clean(end))
            .or_else(|| (start + 1..=longest).rev().find(|&end| ends_clean(end)))
            .unwrap_or(longest);
        let block = &words[start..end];
        let lines = split_lines(block, start, &limits, limits.lines).map_or_else(
            || std::iter::once(start..end).collect(),
            |lines| lines.ranges,
        );
        segments.push(Segment {
            words: start..end,
            lines,
            start_us: block[0].start_us,
            end_us: block[block.len() - 1].end_us,
        });
        start = end;
    }
    stretch(&mut segments, words, &limits);
    segments
}

/// Gives short blocks the minimum duration and the reading time, without
/// running into the next block.
fn stretch(segments: &mut [Segment], words: &[SegmentWord], limits: &Limits) {
    for index in 0..segments.len() {
        let next_start = segments
            .get(index + 1)
            .map_or(i64::MAX, |next| next.start_us);
        let segment = &mut segments[index];
        let mut wanted = limits.min_us;
        if let Some(per_second) = limits.chars_per_second {
            let text = chars(&words[segment.words.clone()]) as f32;
            wanted = wanted.max(((text / per_second) * 1_000_000.0) as i64);
        }
        let wanted = wanted.min(limits.max_us);
        let target = segment.start_us + wanted;
        if segment.end_us < target {
            segment.end_us = target.min(next_start).max(segment.end_us);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contractions_and_conjunctions_are_function_words() {
        for word in [
            "do", "da", "no", "na", "ao", "à", "pelo", "pela", "num", "numa", "e", "De",
        ] {
            assert!(is_function_word(word), "{word}");
        }
        for word in ["casa", "de,", "que?", "vídeo"] {
            assert!(!is_function_word(word), "{word}");
        }
    }
}
