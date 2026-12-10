//! The transcripts of a project: which model made each one and its words
//! (docs/ESPECIFICACAO.md sections 4 and 9.2).
//!
//! A transcript enters the project as a command, like any edit: undoing it
//! brings back the transcript that was there before. Correcting the text of
//! a word is a command too.

use ae_core::project::AssetId;
use ae_core::time::Micros;
use ae_core::words::{Word, WordId};
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use crate::project::{ProjectStore, StoreError};

/// Where a transcript came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptInfo {
    /// Id of the model in the manifest.
    pub model: String,
    pub language: String,
    /// Key of the transcription in the cache.
    pub cache_key: String,
}

/// A whole transcript, as a command stores it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptRecord {
    pub info: TranscriptInfo,
    pub words: Vec<Word>,
}

const WORD_COLUMNS: &str =
    "id, asset_id, text, heard, start_us, end_us, confidence, speaker, filler";

type WordRow = (i64, i64, String, String, i64, i64, f64, Option<i64>, bool);

fn read_word(row: &rusqlite::Row<'_>) -> rusqlite::Result<WordRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
    ))
}

fn word_from(row: WordRow) -> Word {
    let (id, asset_id, text, heard, start, end, confidence, speaker, filler) = row;
    Word {
        id: WordId(id),
        asset_id: AssetId(asset_id),
        text,
        heard,
        start: Micros(start),
        end: Micros(end),
        confidence: confidence as f32,
        speaker: speaker.and_then(|speaker| u8::try_from(speaker).ok()),
        is_filler: filler,
    }
}

fn select_words(conn: &rusqlite::Connection, asset: AssetId) -> Result<Vec<Word>, StoreError> {
    let mut statement = conn.prepare(&format!(
        "SELECT {WORD_COLUMNS} FROM word WHERE asset_id = ?1 ORDER BY start_us, id"
    ))?;
    let rows = statement.query_map(params![asset.0], read_word)?;
    let mut words = Vec::new();
    for row in rows {
        words.push(word_from(row?));
    }
    Ok(words)
}

fn select_info(
    conn: &rusqlite::Connection,
    asset: AssetId,
) -> Result<Option<TranscriptInfo>, StoreError> {
    Ok(conn
        .query_row(
            "SELECT model, language, cache_key FROM transcript WHERE asset_id = ?1",
            params![asset.0],
            |row| {
                Ok(TranscriptInfo {
                    model: row.get(0)?,
                    language: row.get(1)?,
                    cache_key: row.get(2)?,
                })
            },
        )
        .optional()?)
}

fn insert_word(transaction: &Transaction<'_>, word: &Word) -> Result<(), StoreError> {
    transaction.execute(
        &format!("INSERT INTO word ({WORD_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"),
        params![
            word.id.0,
            word.asset_id.0,
            word.text,
            word.heard,
            word.start.0,
            word.end.0,
            f64::from(word.confidence),
            word.speaker.map(i64::from),
            word.is_filler,
        ],
    )?;
    Ok(())
}

/// Gives ids to the words that have none, from `next` on.
pub fn number_words(words: &mut [Word], next: &mut i64) {
    for word in words {
        if word.id.0 == 0 {
            word.id = WordId(*next);
        }
        *next = (*next).max(word.id.0 + 1);
    }
}

pub(crate) fn next_word_id(transaction: &Transaction<'_>) -> Result<i64, StoreError> {
    Ok(
        transaction.query_row("SELECT COALESCE(MAX(id), 0) + 1 FROM word", [], |row| {
            row.get(0)
        })?,
    )
}

/// Replaces the transcript of `asset`, which must be `before` as stored.
pub(crate) fn write_transcript(
    transaction: &Transaction<'_>,
    asset: AssetId,
    before: Option<&TranscriptRecord>,
    after: Option<&TranscriptRecord>,
) -> Result<(), StoreError> {
    let stored_info = select_info(transaction, asset)?;
    let stored_words = select_words(transaction, asset)?;
    let expected_info = before.map(|record| &record.info);
    let expected_words: &[Word] = before.map_or(&[], |record| record.words.as_slice());
    if stored_info.as_ref() != expected_info || stored_words != expected_words {
        return Err(StoreError::Conflict(format!(
            "the transcript of asset {} was changed",
            asset.0
        )));
    }
    transaction.execute("DELETE FROM word WHERE asset_id = ?1", params![asset.0])?;
    transaction.execute(
        "DELETE FROM transcript WHERE asset_id = ?1",
        params![asset.0],
    )?;
    if let Some(record) = after {
        transaction.execute(
            "INSERT INTO transcript (asset_id, model, language, cache_key) VALUES (?1, ?2, ?3, ?4)",
            params![
                asset.0,
                record.info.model,
                record.info.language,
                record.info.cache_key
            ],
        )?;
        for word in &record.words {
            if word.asset_id != asset {
                return Err(StoreError::Conflict(format!(
                    "word {} belongs to another asset",
                    word.id.0
                )));
            }
            insert_word(transaction, word)?;
        }
    }
    Ok(())
}

/// Changes one word, which must be `before` as stored.
pub(crate) fn write_word(
    transaction: &Transaction<'_>,
    before: &Word,
    after: &Word,
) -> Result<(), StoreError> {
    if before.id != after.id || before.asset_id != after.asset_id {
        return Err(StoreError::Conflict(
            "a correction cannot move a word to another id or asset".into(),
        ));
    }
    let stored = transaction
        .query_row(
            &format!("SELECT {WORD_COLUMNS} FROM word WHERE id = ?1"),
            params![before.id.0],
            read_word,
        )
        .optional()?
        .map(word_from);
    if stored.as_ref() != Some(before) {
        return Err(StoreError::Conflict(format!(
            "word {} was changed",
            before.id.0
        )));
    }
    transaction.execute(
        "UPDATE word SET text = ?2, heard = ?3, start_us = ?4, end_us = ?5, confidence = ?6,
                         speaker = ?7, filler = ?8
         WHERE id = ?1",
        params![
            after.id.0,
            after.text,
            after.heard,
            after.start.0,
            after.end.0,
            f64::from(after.confidence),
            after.speaker.map(i64::from),
            after.is_filler,
        ],
    )?;
    Ok(())
}

impl ProjectStore {
    /// The id the next stored word gets, for words that need theirs before
    /// they are stored (a command that anchors operations to them).
    pub fn next_word_id(&self) -> Result<i64, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT COALESCE(MAX(id), 0) + 1 FROM word", [], |row| {
                row.get(0)
            })?)
    }

    /// A setting of the project, such as its glossary.
    pub fn setting(&self, key: &str) -> Result<Option<serde_json::Value>, StoreError> {
        let text: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM setting WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(text.as_deref().map(serde_json::from_str).transpose()?)
    }

    /// Stores a setting of the project. Settings are not edits: they do not
    /// go on the undo stack.
    pub fn set_setting(&self, key: &str, value: &serde_json::Value) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    /// The words of one asset, in order; empty before it is transcribed.
    pub fn words(&self, asset: AssetId) -> Result<Vec<Word>, StoreError> {
        select_words(&self.conn, asset)
    }

    /// Where the transcript of an asset came from, if it has one.
    pub fn transcript_info(&self, asset: AssetId) -> Result<Option<TranscriptInfo>, StoreError> {
        select_info(&self.conn, asset)
    }

    /// The transcript of an asset as a command stores it.
    pub fn transcript(&self, asset: AssetId) -> Result<Option<TranscriptRecord>, StoreError> {
        match self.transcript_info(asset)? {
            Some(info) => Ok(Some(TranscriptRecord {
                info,
                words: self.words(asset)?,
            })),
            None => Ok(None),
        }
    }
}
