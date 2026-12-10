//! Editing by the text (docs/ESPECIFICACAO.md sections 9.1 and 9.3): the
//! transcript entering the project, deleting and restoring words, correcting
//! their text, and the fillers and takes found in them.
//!
//! Deleting words is a cut the user made: manual, accepted and pinned, and
//! anchored to the first word deleted. The text of the words is only ever
//! what is shown and what the captions will say: correcting it never moves a
//! cut.

use std::collections::BTreeSet;

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_core::words::{normalize, Word, WordId};
use ae_store::{Applied, Change, ProjectStore, TranscriptInfo, TranscriptRecord};
use serde_json::json;

use crate::project::CutsError;
use crate::reprocess::reprocess;
use crate::speech::{
    filler_operations, find_fillers, find_takes, take_operations, FILLERS_MODULE, TAKES_MODULE,
};

/// Words this far apart have a pause between them.
const PAUSE: Micros = Micros::from_millis(150);

/// Why a manual cut was made from the text.
const TEXT_REASON: &str = "text";

/// The operations of `asset` that a module made, or that the user made.
fn operations_of(store: &ProjectStore, asset: &MediaAsset) -> Result<Vec<Operation>, CutsError> {
    Ok(store
        .operations(Some(asset.id))?
        .into_iter()
        .filter(|operation| operation.kind == OpKind::Cut)
        .collect())
}

/// The fillers and takes of `words` as suggestions, replacing the earlier
/// unadjusted suggestions of those modules.
fn speech_changes(
    existing: &[Operation],
    asset: &MediaAsset,
    words: &[Word],
    speech: &[SourceRange],
    run_id: i64,
) -> Vec<Change> {
    let fillers = find_fillers(words, speech, asset.probe.duration);
    let takes = find_takes(words);
    let mut changes = Vec::new();
    for (module, suggested) in [
        (
            FILLERS_MODULE,
            filler_operations(asset.id, words, &fillers, run_id),
        ),
        (
            TAKES_MODULE,
            take_operations(asset.id, words, &takes, run_id),
        ),
    ] {
        let replacement = reprocess(existing, suggested, module);
        changes.extend(
            replacement
                .delete
                .into_iter()
                .map(|op| Change::Delete { op }),
        );
        changes.extend(
            replacement
                .insert
                .into_iter()
                .map(|op| Change::Insert { op }),
        );
    }
    changes
}

/// Puts a transcript in the project, in place of the one it had, with its
/// fillers and takes as suggestions, as one command. `words` come from the
/// transcription, in order; their ids and filler marks are given here.
pub fn adopt_transcript(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    info: TranscriptInfo,
    mut words: Vec<Word>,
    speech: &[SourceRange],
) -> Result<Applied, CutsError> {
    let mut next = store.next_word_id()?;
    for word in &mut words {
        word.id = WordId(0);
        word.asset_id = asset.id;
        word.is_filler = false;
    }
    ae_store::number_words(&mut words, &mut next);
    for filler in find_fillers(&words, speech, asset.probe.duration) {
        if let Some(index) = filler.word {
            words[index].is_filler = true;
        }
    }
    let run_id = i64::try_from(store.revision()? + 1).unwrap_or(i64::MAX);
    let existing = operations_of(store, asset)?;
    let mut changes = vec![Change::Transcript {
        asset_id: asset.id,
        before: store.transcript(asset.id)?,
        after: Some(TranscriptRecord {
            info,
            words: words.clone(),
        }),
    }];
    changes.extend(speech_changes(&existing, asset, &words, speech, run_id));
    Ok(store.apply("transcript.set", changes)?)
}

/// Looks for fillers and takes again in the words as they are now.
pub fn suggest_speech_cuts(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    speech: &[SourceRange],
) -> Result<Applied, CutsError> {
    let words = store.words(asset.id)?;
    let run_id = i64::try_from(store.revision()? + 1).unwrap_or(i64::MAX);
    let existing = operations_of(store, asset)?;
    let changes = speech_changes(&existing, asset, &words, speech, run_id);
    Ok(store.apply("speech.suggest", changes)?)
}

/// Runs of consecutive words among `selected`, as index ranges into `words`.
fn runs(words: &[Word], selected: &BTreeSet<WordId>) -> Vec<std::ops::Range<usize>> {
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    for (index, word) in words.iter().enumerate() {
        if !selected.contains(&word.id) {
            continue;
        }
        match runs.last_mut() {
            Some(run) if run.end == index => run.end = index + 1,
            _ => runs.push(index..index + 1),
        }
    }
    runs
}

/// What deleting the words `run` removes: the words, and when they are a
/// phrase of their own (a pause before them), the pause after them too, so
/// a single pause is left where the phrase was.
fn deleted_range(words: &[Word], run: &std::ops::Range<usize>, duration: Micros) -> SourceRange {
    let (first, last) = (&words[run.start], &words[run.end - 1]);
    let pause_before = run
        .start
        .checked_sub(1)
        .and_then(|before| words.get(before))
        .is_none_or(|previous| first.start - previous.end >= PAUSE);
    let next_start = words.get(run.end).map_or(duration, |next| next.start);
    let end = if pause_before { next_start } else { last.end };
    SourceRange::new(first.start, end.max(last.end).min(duration))
}

fn text_cut(asset: &MediaAsset, words: &[Word], run: &std::ops::Range<usize>) -> Operation {
    let range = deleted_range(words, run, asset.probe.duration);
    let ids: Vec<i64> = words[run.clone()].iter().map(|word| word.id.0).collect();
    Operation {
        id: OpId(0),
        kind: OpKind::Cut,
        anchor: Anchor::Word {
            asset_id: asset.id,
            word_id: words[run.start].id.0,
        },
        range,
        params: json!({ "reason": TEXT_REASON, "words": ids }),
        origin: Origin::Manual,
        state: OpState::Accepted,
        pinned: true,
        confidence: None,
        revision: 0,
    }
}

/// The words a cut made from the text removed.
fn text_cut_words(operation: &Operation) -> Option<BTreeSet<WordId>> {
    if operation.params.get("reason")?.as_str()? != TEXT_REASON {
        return None;
    }
    Some(
        operation
            .params
            .get("words")?
            .as_array()?
            .iter()
            .filter_map(serde_json::Value::as_i64)
            .map(WordId)
            .collect(),
    )
}

/// Deletes words from the text: each run of consecutive words becomes a
/// manual cut. Words already removed by a cut are left as they are.
pub fn delete_words(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    ids: &[WordId],
) -> Result<Applied, CutsError> {
    let words = store.words(asset.id)?;
    let existing = operations_of(store, asset)?;
    let removed = |word: &Word| {
        existing.iter().any(|operation| {
            operation.state == OpState::Accepted
                && operation.range.start <= word.start
                && word.end <= operation.range.end
        })
    };
    let selected: BTreeSet<WordId> = words
        .iter()
        .filter(|word| ids.contains(&word.id) && !removed(word))
        .map(|word| word.id)
        .collect();
    if ids
        .iter()
        .any(|id| !words.iter().any(|word| word.id == *id))
    {
        return Err(CutsError::UnknownWord);
    }
    let changes = runs(&words, &selected)
        .iter()
        .map(|run| Change::Insert {
            op: text_cut(asset, &words, run),
        })
        .collect();
    Ok(store.apply("text.delete", changes)?)
}

/// Brings deleted words back. A cut made from the text shrinks to the words
/// that stay deleted (or goes); an accepted suggestion over them is rejected.
pub fn restore_words(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    ids: &[WordId],
) -> Result<Applied, CutsError> {
    let words = store.words(asset.id)?;
    let restored: BTreeSet<WordId> = ids.iter().copied().collect();
    let touched: Vec<&Word> = words
        .iter()
        .filter(|word| restored.contains(&word.id))
        .collect();
    if touched.len() != restored.len() {
        return Err(CutsError::UnknownWord);
    }
    let mut changes = Vec::new();
    let mut inserted = Vec::new();
    for operation in operations_of(store, asset)? {
        if operation.state != OpState::Accepted {
            continue;
        }
        let covers = |word: &&Word| operation.range.overlaps(word.range());
        if !touched.iter().any(covers) {
            continue;
        }
        match text_cut_words(&operation) {
            Some(deleted) => {
                let left: BTreeSet<WordId> = deleted.difference(&restored).copied().collect();
                let mut pieces: Vec<Operation> = runs(&words, &left)
                    .iter()
                    .map(|run| text_cut(asset, &words, run))
                    .collect();
                if pieces.is_empty() {
                    changes.push(Change::Delete { op: operation });
                } else {
                    let first = pieces.remove(0);
                    changes.push(Change::Update {
                        after: Operation {
                            id: operation.id,
                            ..first
                        },
                        before: operation,
                    });
                    inserted.extend(pieces);
                }
            }
            // Someone else's cut: the user does not want it over these words.
            None => changes.push(Change::Update {
                after: Operation {
                    state: OpState::Rejected,
                    ..operation.clone()
                },
                before: operation,
            }),
        }
    }
    changes.extend(inserted.into_iter().map(|op| Change::Insert { op }));
    Ok(store.apply("text.restore", changes)?)
}

/// Corrects the text of one word. The word becomes certain; its time stays.
pub fn correct_word(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: WordId,
    text: &str,
) -> Result<Applied, CutsError> {
    let text = text.trim();
    if text.is_empty() || text.split_whitespace().count() != 1 {
        return Err(CutsError::InvalidText);
    }
    let before = store
        .words(asset.id)?
        .into_iter()
        .find(|word| word.id == id)
        .ok_or(CutsError::UnknownWord)?;
    if before.text == text && before.confidence >= 1.0 {
        return Ok(store.apply("text.correct", Vec::new())?);
    }
    let after = Word {
        text: text.to_owned(),
        confidence: 1.0,
        ..before.clone()
    };
    Ok(store.apply("text.correct", vec![Change::Word { before, after }])?)
}

/// Replaces every whole word equal to `find` (ignoring case and the
/// punctuation around it) by `replacement`, keeping that punctuation. One
/// command, whatever the number of words. Returns it and how many changed.
pub fn replace_text(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    find: &str,
    replacement: &str,
) -> Result<(Applied, usize), CutsError> {
    let wanted = normalize(find);
    let replacement = replacement.trim();
    if wanted.is_empty() || wanted.contains(char::is_whitespace) || replacement.is_empty() {
        return Err(CutsError::InvalidText);
    }
    let changes: Vec<Change> = store
        .words(asset.id)?
        .into_iter()
        .filter(|word| word.normalized() == wanted)
        .filter_map(|before| {
            // The punctuation around the word stays where it was.
            let core = before.text.trim_matches(|c: char| !c.is_alphanumeric());
            let at = before.text.find(core)?;
            let text = format!(
                "{}{replacement}{}",
                &before.text[..at],
                &before.text[at + core.len()..]
            );
            (text != before.text).then(|| Change::Word {
                after: Word {
                    text,
                    confidence: 1.0,
                    ..before.clone()
                },
                before,
            })
        })
        .collect();
    let count = changes.len();
    Ok((store.apply("text.replace", changes)?, count))
}

/// The word of a transcript under each cut that removes it, for the view:
/// `true` for the words no longer in the result.
pub fn removed_words(words: &[Word], operations: &[Operation]) -> Vec<bool> {
    let cuts: Vec<SourceRange> = operations
        .iter()
        .filter(|operation| operation.kind == OpKind::Cut && operation.state == OpState::Accepted)
        .map(|operation| operation.range)
        .collect();
    words
        .iter()
        .map(|word| {
            // Most of the word inside a cut: it is not heard any more.
            let length = word.range().duration().0.max(1);
            let inside: i64 = cuts
                .iter()
                .filter_map(|cut| cut.intersection(word.range()))
                .map(|common| common.duration().0)
                .sum();
            inside * 2 > length
        })
        .collect()
}

/// Copies the words heard into the shape the project keeps.
pub fn words_from(
    asset: &MediaAsset,
    heard: impl IntoIterator<Item = (String, Micros, Micros, f32)>,
) -> Vec<Word> {
    heard
        .into_iter()
        .map(|(text, start, end, confidence)| Word {
            id: WordId(0),
            asset_id: asset.id,
            heard: text.clone(),
            text,
            start,
            end,
            confidence,
            speaker: None,
            is_filler: false,
        })
        .collect()
}

/// The text that is left once the accepted cuts are applied.
pub fn remaining_text(words: &[Word], operations: &[Operation]) -> String {
    words
        .iter()
        .zip(removed_words(words, operations))
        .filter(|(_, removed)| !removed)
        .map(|(word, _)| word.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}
