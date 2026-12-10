//! Hesitations, filler words and repeated takes, found in the words of a
//! transcript (docs/ESPECIFICACAO.md section 9.1, docs/adr/0013).
//!
//! Like the cuts of the silences, everything found here is a suggestion: a
//! cut the user accepts or rejects. Words that are fillers only in some
//! sentences ("é", "tipo", "então"...) count only when they stand alone
//! between pauses or come twice in a row.

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::time::Micros;
use ae_core::words::Word;
use serde_json::json;

/// Name under which the filler detector signs its operations.
pub const FILLERS_MODULE: &str = "fillers";
/// Name under which the take detector signs its operations.
pub const TAKES_MODULE: &str = "takes";

/// Always a hesitation, wherever they are.
const HESITATIONS: &[&str] = &[
    "hã", "ãh", "ã", "hum", "humm", "hmm", "hm", "ahn", "uhn", "eh", "éh", "né",
];
/// Fillers only when isolated by pauses or repeated: otherwise they are
/// verbs and adverbs among the most common of the language.
const AMBIGUOUS: &[&str] = &["é", "tipo", "então", "assim", "sabe", "tá", "aí"];
/// A gap between two words this long is a pause.
const PAUSE: Micros = Micros::from_millis(150);
/// Of the pause after a filler, at most this much goes with it.
const PAUSE_TAKEN: Micros = Micros::from_millis(400);
/// Speech the model did not turn into words is a hesitation candidate only
/// when it is this short; longer, it is more likely words the model missed.
const UNHEARD: (Micros, Micros) = (Micros::from_millis(100), Micros::from_millis(1_000));
/// A pause this long separates two phrases.
const PHRASE_PAUSE: Micros = Micros::from_millis(300);
/// Takes further apart than this are not the same sentence said again.
const TAKE_WINDOW: Micros = Micros::from_millis(20_000);
/// Share of the words of the first take found at the start of the second.
const TAKE_SIMILARITY: f64 = 0.6;

/// Why something is a filler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillerKind {
    /// "hã", "hum", a stretched vowel: always a hesitation.
    Hesitation,
    /// An ambiguous word alone between pauses.
    Isolated,
    /// An ambiguous word said twice in a row: the first one.
    Repeated,
    /// Speech the voice detector heard and the model did not write down.
    Unheard,
}

impl FillerKind {
    fn reason(self) -> &'static str {
        match self {
            Self::Hesitation => "hesitation",
            Self::Isolated => "filler",
            Self::Repeated => "repeated",
            Self::Unheard => "unheard",
        }
    }

    fn confidence(self) -> f32 {
        match self {
            Self::Hesitation => 0.9,
            Self::Repeated => 0.8,
            Self::Isolated => 0.7,
            Self::Unheard => 0.5,
        }
    }
}

/// One filler found.
#[derive(Debug, Clone, PartialEq)]
pub struct Filler {
    /// Index of the word in the transcript; `None` for unheard speech.
    pub word: Option<usize>,
    /// What to cut: the filler and part of the pause after it.
    pub cut: SourceRange,
    pub kind: FillerKind,
}

/// A vowel held: "éé", "ããã", "aaa", "hãã".
fn is_stretched(text: &str) -> bool {
    let letters: Vec<char> = text.trim_start_matches('h').chars().collect();
    letters.len() >= 2
        && letters.iter().all(|&letter| letter == letters[0])
        && "aãáâeéêiíoóôuú".contains(letters[0])
}

/// Where the next sound after `index` starts: the next word, or the end.
fn next_sound(words: &[Word], index: usize, duration: Micros) -> Micros {
    words.get(index + 1).map_or(duration, |next| next.start)
}

fn previous_sound(words: &[Word], index: usize) -> Micros {
    index
        .checked_sub(1)
        .and_then(|before| words.get(before))
        .map_or(Micros::ZERO, |previous| previous.end)
}

/// The cut of a filler word: the word, and of the pause after it as much as
/// [`PAUSE_TAKEN`], so the pause before it is what remains.
fn filler_cut(words: &[Word], index: usize, duration: Micros) -> SourceRange {
    let word = &words[index];
    let after = (next_sound(words, index, duration) - word.end).max(Micros::ZERO);
    SourceRange::new(word.start, word.end + after.min(PAUSE_TAKEN))
}

/// Finds the fillers of a transcript. `words` are in order, in the time of
/// the media; `speech` is what the voice detector found.
pub fn find_fillers(words: &[Word], speech: &[SourceRange], duration: Micros) -> Vec<Filler> {
    let mut found = Vec::new();
    for (index, word) in words.iter().enumerate() {
        let text = word.normalized();
        if text.is_empty() {
            continue;
        }
        let kind = if HESITATIONS.contains(&text.as_str()) || is_stretched(&text) {
            Some(FillerKind::Hesitation)
        } else if AMBIGUOUS.contains(&text.as_str()) {
            let next_same = words
                .get(index + 1)
                .is_some_and(|next| next.normalized() == text);
            let alone = word.start - previous_sound(words, index) >= PAUSE
                && next_sound(words, index, duration) - word.end >= PAUSE;
            if next_same {
                Some(FillerKind::Repeated)
            } else if alone {
                Some(FillerKind::Isolated)
            } else {
                None
            }
        } else {
            None
        };
        if let Some(kind) = kind {
            found.push(Filler {
                word: Some(index),
                cut: filler_cut(words, index, duration),
                kind,
            });
        }
    }

    // Speech with no word in it: a hesitation the model left out.
    for range in speech {
        let length = range.duration();
        if length < UNHEARD.0 || length > UNHEARD.1 {
            continue;
        }
        let covered: i64 = words
            .iter()
            .filter_map(|word| word.range().intersection(*range))
            .map(|common| common.duration().0)
            .sum();
        if covered * 5 < length.0 {
            found.push(Filler {
                word: None,
                cut: *range,
                kind: FillerKind::Unheard,
            });
        }
    }
    found.sort_by_key(|filler| filler.cut.start);
    found
}

/// A take said again: the first one, cut.
#[derive(Debug, Clone, PartialEq)]
pub struct Take {
    /// Indexes of the words of the abandoned take.
    pub abandoned: std::ops::Range<usize>,
    /// Indexes of the words of the take that is kept.
    pub kept: std::ops::Range<usize>,
    /// From the start of the abandoned take to the start of the kept one.
    pub cut: SourceRange,
    /// Share of the abandoned words found at the start of the kept take.
    pub similarity: f64,
}

/// The phrases of a transcript: runs of words with no pause between them.
fn phrases(words: &[Word]) -> Vec<std::ops::Range<usize>> {
    let mut phrases = Vec::new();
    let mut start = 0;
    for index in 1..=words.len() {
        let ends =
            index == words.len() || words[index].start - words[index - 1].end >= PHRASE_PAUSE;
        if ends {
            if index > start {
                phrases.push(start..index);
            }
            start = index;
        }
    }
    phrases
}

/// Length of the longest common subsequence of two lists of words.
fn common_words(a: &[String], b: &[String]) -> usize {
    let mut previous = vec![0usize; b.len() + 1];
    for left in a {
        let mut current = vec![0usize; b.len() + 1];
        for (column, right) in b.iter().enumerate() {
            current[column + 1] = if left == right {
                previous[column] + 1
            } else {
                previous[column + 1].max(current[column])
            };
        }
        previous = current;
    }
    previous[b.len()]
}

/// Finds the takes the speaker abandoned and said again: a phrase whose
/// words mostly open the next phrase, which is longer (the first one was
/// interrupted), within [`TAKE_WINDOW`]. The last take is the one kept.
pub fn find_takes(words: &[Word]) -> Vec<Take> {
    let phrases = phrases(words);
    let texts: Vec<Vec<String>> = phrases
        .iter()
        .map(|phrase| words[phrase.clone()].iter().map(Word::normalized).collect())
        .collect();
    let mut takes = Vec::new();
    for index in 0..phrases.len().saturating_sub(1) {
        let (first, second) = (&phrases[index], &phrases[index + 1]);
        let (a, b) = (&texts[index], &texts[index + 1]);
        if a.len() < 2 || b.len() <= a.len() {
            continue;
        }
        let gap = words[second.start].start - words[first.end - 1].end;
        if gap > TAKE_WINDOW {
            continue;
        }
        // A word or two may change in the second take.
        let opening = &b[..(a.len() + 2).min(b.len())];
        let similarity = common_words(a, opening) as f64 / a.len() as f64;
        if similarity >= TAKE_SIMILARITY {
            takes.push(Take {
                abandoned: first.clone(),
                kept: second.clone(),
                cut: SourceRange::new(words[first.start].start, words[second.start].start),
                similarity,
            });
        }
    }
    takes
}

fn suggestion(
    word: Option<&Word>,
    range: SourceRange,
    params: serde_json::Value,
    confidence: f32,
    module: &str,
    run_id: i64,
    asset_id: ae_core::project::AssetId,
) -> Operation {
    Operation {
        id: OpId(0),
        kind: OpKind::Cut,
        anchor: match word {
            Some(word) => Anchor::Word {
                asset_id,
                word_id: word.id.0,
            },
            None => Anchor::Source {
                asset_id,
                at: range.start,
            },
        },
        range,
        params,
        origin: Origin::Auto {
            run_id,
            module: module.to_owned(),
        },
        state: OpState::Suggested,
        pinned: false,
        confidence: Some(confidence),
        revision: 0,
    }
}

/// The cuts that remove the fillers, as suggestions signed by run `run_id`.
pub fn filler_operations(
    asset_id: ae_core::project::AssetId,
    words: &[Word],
    fillers: &[Filler],
    run_id: i64,
) -> Vec<Operation> {
    fillers
        .iter()
        .map(|filler| {
            let word = filler.word.and_then(|index| words.get(index));
            suggestion(
                word,
                filler.cut,
                json!({
                    "reason": filler.kind.reason(),
                    "text": word.map(|word| word.text.as_str()),
                }),
                filler.kind.confidence(),
                FILLERS_MODULE,
                run_id,
                asset_id,
            )
        })
        .collect()
}

/// The cuts that remove the abandoned takes, as suggestions signed by run
/// `run_id`.
pub fn take_operations(
    asset_id: ae_core::project::AssetId,
    words: &[Word],
    takes: &[Take],
    run_id: i64,
) -> Vec<Operation> {
    takes
        .iter()
        .map(|take| {
            let text: Vec<&str> = words[take.abandoned.clone()]
                .iter()
                .map(|word| word.text.as_str())
                .collect();
            suggestion(
                words.get(take.abandoned.start),
                take.cut,
                json!({ "reason": "take", "text": text.join(" ") }),
                take.similarity.clamp(0.0, 1.0) as f32,
                TAKES_MODULE,
                run_id,
                asset_id,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use ae_core::project::AssetId;
    use ae_core::words::{normalize, WordId};

    use super::*;

    fn ms(value: i64) -> Micros {
        Micros::from_millis(value)
    }

    /// Words at the given times, as `(text, start, end)` in milliseconds.
    fn transcript(list: &[(&str, i64, i64)]) -> Vec<Word> {
        list.iter()
            .enumerate()
            .map(|(index, &(text, start, end))| Word {
                id: WordId(index as i64 + 1),
                asset_id: AssetId(1),
                text: text.into(),
                heard: text.into(),
                start: ms(start),
                end: ms(end),
                confidence: 0.9,
                speaker: None,
                is_filler: false,
            })
            .collect()
    }

    fn found<'a>(words: &'a [Word], speech: &[SourceRange]) -> Vec<(Option<&'a str>, FillerKind)> {
        find_fillers(words, speech, ms(60_000))
            .iter()
            .map(|filler| {
                (
                    filler.word.map(|index| words[index].text.as_str()),
                    filler.kind,
                )
            })
            .collect()
    }

    #[test]
    fn an_ambiguous_word_counts_only_alone_or_repeated() {
        // The fixture: "é" as a verb twice, and once alone between pauses.
        let words = transcript(&[
            ("dica", 13_262, 13_743),
            ("é", 13_743, 13_874),
            ("gravar", 13_874, 14_338),
            ("silencioso.", 15_043, 16_222),
            ("É,", 16_522, 16_734),
            ("A", 16_984, 17_068),
            ("segunda", 17_068, 17_729),
            ("tipo", 28_770, 29_329),
            ("As", 29_529, 29_717),
            ("então", 40_000, 40_300),
            ("então", 40_300, 40_600),
            ("vamos", 40_600, 41_000),
        ]);
        assert_eq!(
            found(&words, &[]),
            [
                (Some("É,"), FillerKind::Isolated),
                (Some("tipo"), FillerKind::Isolated),
                (Some("então"), FillerKind::Repeated),
            ]
        );
        let fillers = find_fillers(&words, &[], ms(60_000));
        // The filler and the pause after it, up to the next word.
        assert_eq!(fillers[0].cut, SourceRange::new(ms(16_522), ms(16_984)));
        assert_eq!(fillers[1].cut, SourceRange::new(ms(28_770), ms(29_529)));
        // Said twice: the first one goes, with no pause to take.
        assert_eq!(fillers[2].cut, SourceRange::new(ms(40_000), ms(40_300)));
    }

    #[test]
    fn hesitations_count_anywhere() {
        let words = transcript(&[
            ("Então", 0, 300),
            ("hum,", 300, 500),
            ("ééé", 500, 900),
            ("vamos", 900, 1_200),
            ("né?", 1_200, 1_400),
            ("Hã", 5_000, 5_300),
        ]);
        let kinds: Vec<FillerKind> = found(&words, &[])
            .into_iter()
            .map(|(_, kind)| kind)
            .collect();
        assert_eq!(kinds, [FillerKind::Hesitation; 4]);
        // A long pause after the last one: only part of it goes with it.
        let last = find_fillers(&words, &[], ms(60_000)).pop().unwrap();
        assert_eq!(last.cut, SourceRange::new(ms(5_000), ms(5_700)));
        // "Então" opens the sentence and is followed by speech: not a filler.
        assert!(found(&words, &[])
            .iter()
            .all(|(text, _)| *text != Some("Então")));
    }

    #[test]
    fn short_speech_with_no_word_is_a_candidate() {
        let words = transcript(&[("Olá", 1_000, 1_400), ("pessoal", 1_400, 2_000)]);
        let speech = [
            SourceRange::new(ms(1_000), ms(2_000)),
            // Nothing written down here: a hesitation the model left out.
            SourceRange::new(ms(2_400), ms(2_700)),
            // Too long to be a hesitation.
            SourceRange::new(ms(5_000), ms(7_000)),
            // Too short to be anything.
            SourceRange::new(ms(8_000), ms(8_050)),
        ];
        let fillers = find_fillers(&words, &speech, ms(10_000));
        assert_eq!(fillers.len(), 1);
        assert_eq!(fillers[0].kind, FillerKind::Unheard);
        assert_eq!(fillers[0].cut, speech[1]);
        assert_eq!(fillers[0].word, None);
    }

    #[test]
    fn an_abandoned_take_is_cut_up_to_the_one_kept() {
        // The fixture: "Hoje vamos falar sobre" broken off and said again.
        let words = transcript(&[
            ("canal.", 4_080, 4_700),
            ("Hoje", 5_100, 5_504),
            ("vamos", 5_504, 5_969),
            ("falar", 5_969, 6_382),
            ("sobre", 6_382, 7_103),
            ("Hoje", 8_008, 8_408),
            ("vamos", 8_408, 8_873),
            ("falar", 8_873, 9_318),
            ("sobre", 9_318, 9_791),
            ("edição", 9_791, 10_339),
            ("de", 10_339, 10_501),
            ("vídeo.", 10_501, 11_088),
            // Said again later, but a sentence of its own, not a take.
            ("Hoje", 30_000, 30_400),
            ("vamos", 30_400, 30_800),
        ]);
        let takes = find_takes(&words);
        assert_eq!(takes.len(), 1, "{takes:?}");
        assert_eq!(takes[0].abandoned, 1..5);
        assert_eq!(takes[0].kept, 5..12);
        assert_eq!(takes[0].cut, SourceRange::new(ms(5_100), ms(8_008)));
        assert!((takes[0].similarity - 1.0).abs() < 1e-9);

        let operations = take_operations(AssetId(1), &words, &takes, 3);
        assert_eq!(operations[0].params["text"], "Hoje vamos falar sobre");
        assert_eq!(
            operations[0].anchor,
            Anchor::Word {
                asset_id: AssetId(1),
                word_id: 2
            }
        );
        assert_eq!(
            operations[0].origin,
            Origin::Auto {
                run_id: 3,
                module: TAKES_MODULE.into()
            }
        );
    }

    #[test]
    fn a_take_needs_the_same_words_and_a_longer_second_try() {
        // Different words: two sentences, not a take.
        let different = transcript(&[
            ("Primeiro", 0, 400),
            ("ponto", 400, 800),
            ("Segundo", 2_000, 2_400),
            ("ponto", 2_400, 2_800),
            ("importante", 2_800, 3_300),
        ]);
        assert!(find_takes(&different).is_empty());
        // The same words, but the second try is not longer: a repetition
        // for emphasis, not a take broken off.
        let emphasis = transcript(&[
            ("muito", 0, 400),
            ("bom", 400, 800),
            ("muito", 2_000, 2_400),
            ("bom", 2_400, 2_800),
        ]);
        assert!(find_takes(&emphasis).is_empty());
        // One word changed in the second take still matches.
        let changed = transcript(&[
            ("A", 0, 100),
            ("gente", 100, 400),
            ("vai", 400, 700),
            ("ver", 700, 900),
            ("A", 2_000, 2_100),
            ("gente", 2_100, 2_400),
            ("vai", 2_400, 2_700),
            ("mostrar", 2_700, 3_100),
            ("tudo", 3_100, 3_500),
        ]);
        let takes = find_takes(&changed);
        assert_eq!(takes.len(), 1);
        assert!((takes[0].similarity - 0.75).abs() < 1e-9);
    }

    #[test]
    fn stretched_vowels_are_hesitations() {
        assert!(is_stretched("éé"));
        assert!(is_stretched("hããã"));
        assert!(!is_stretched("é"));
        assert!(!is_stretched("ss"));
        assert!(!is_stretched("eé"));
        assert!(is_stretched(&normalize("Aa.")));
    }
}
