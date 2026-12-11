//! Operations, the undo stack and the analysis records of a project
//! (docs/ESPECIFICACAO.md section 4).
//!
//! Every edit is a command: a list of changes to the operations, stored with
//! its inverse and applied in one transaction. Undo and redo replay those
//! lists, so they survive closing the app.

use ae_core::analysis::{AnalysisKind, AnalysisRecord, AnalysisStatus};
use ae_core::ops::{Anchor, OpId, Operation, SourceRange};
use ae_core::project::AssetId;
use ae_core::time::Micros;
use ae_core::words::Word;
use rusqlite::{params, OptionalExtension, Row, Transaction};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::project::{now_ms, ProjectStore, StoreError};
use crate::words::{next_word_id, number_words, write_transcript, write_word, TranscriptRecord};

/// One change to the operations of a project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Change {
    /// Adds an operation. With `id` zero the store picks the id.
    Insert {
        op: Operation,
    },
    Delete {
        op: Operation,
    },
    Update {
        before: Operation,
        after: Operation,
    },
    /// The whole transcript of an asset replaced: a transcription that
    /// finished. Words of `after` with id zero get ids from the store.
    Transcript {
        asset_id: AssetId,
        before: Option<TranscriptRecord>,
        after: Option<TranscriptRecord>,
    },
    /// One word changed: its text corrected, or confirmed.
    Word {
        before: Word,
        after: Word,
    },
}

impl Change {
    fn inverse(&self) -> Self {
        match self {
            Self::Insert { op } => Self::Delete { op: op.clone() },
            Self::Delete { op } => Self::Insert { op: op.clone() },
            Self::Update { before, after } => Self::Update {
                before: after.clone(),
                after: before.clone(),
            },
            Self::Transcript {
                asset_id,
                before,
                after,
            } => Self::Transcript {
                asset_id: *asset_id,
                before: after.clone(),
                after: before.clone(),
            },
            Self::Word { before, after } => Self::Word {
                before: after.clone(),
                after: before.clone(),
            },
        }
    }
}

/// A command as stored in the undo stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandInfo {
    pub id: i64,
    /// What the command did, for example `cuts.accept`; the interface turns
    /// it into a sentence.
    pub kind: String,
    pub revision: u64,
}

/// A command of the undo stack as the history shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub command: CommandInfo,
    /// When the command was first applied, in milliseconds since the Unix epoch.
    pub created_at_ms: i64,
    /// Undone, and still there to be redone.
    pub undone: bool,
}

/// Result of applying a command.
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    /// Revision of the project after the command.
    pub revision: u64,
    /// The changes as stored: inserted operations have their ids and every
    /// touched operation carries the new revision.
    pub changes: Vec<Change>,
}

/// What undo and redo would do next.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UndoState {
    pub undo: Option<CommandInfo>,
    pub redo: Option<CommandInfo>,
}

/// Text of a unit enum as serde names it, without the JSON quotes.
fn enum_text<T: Serialize>(value: &T) -> Result<String, StoreError> {
    match serde_json::to_value(value)? {
        serde_json::Value::String(text) => Ok(text),
        other => Err(StoreError::Corrupt(format!("not a plain name: {other}"))),
    }
}

fn enum_from_text<T: DeserializeOwned>(text: String) -> Result<T, StoreError> {
    Ok(serde_json::from_value(serde_json::Value::String(text))?)
}

type OperationRow = (
    i64,
    String,
    String,
    i64,
    i64,
    String,
    String,
    String,
    bool,
    Option<f64>,
    i64,
);

const OPERATION_COLUMNS: &str =
    "id, kind, anchor, start_us, end_us, params, origin, state, pinned, confidence, revision";

fn read_row(row: &Row<'_>) -> rusqlite::Result<OperationRow> {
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
        row.get(9)?,
        row.get(10)?,
    ))
}

fn operation_from(row: OperationRow) -> Result<Operation, StoreError> {
    let (id, kind, anchor, start, end, params, origin, state, pinned, confidence, revision) = row;
    Ok(Operation {
        id: OpId(id),
        kind: enum_from_text(kind)?,
        anchor: serde_json::from_str(&anchor)?,
        range: SourceRange::new(Micros(start), Micros(end)),
        params: serde_json::from_str(&params)?,
        origin: serde_json::from_str(&origin)?,
        state: enum_from_text(state)?,
        pinned,
        confidence: confidence.map(|value| value as f32),
        revision: u64::try_from(revision).unwrap_or(0),
    })
}

fn asset_of(op: &Operation) -> Option<i64> {
    match op.anchor {
        Anchor::Source { asset_id, .. }
        | Anchor::Word { asset_id, .. }
        | Anchor::Timeline { asset_id, .. } => Some(asset_id.0),
    }
}

fn stored(transaction: &Transaction<'_>, id: OpId) -> Result<Option<Operation>, StoreError> {
    transaction
        .query_row(
            &format!("SELECT {OPERATION_COLUMNS} FROM operation WHERE id = ?1"),
            params![id.0],
            read_row,
        )
        .optional()?
        .map(operation_from)
        .transpose()
}

/// Fails unless the project holds exactly `expected`: an edit prepared from
/// an older view of the project must not overwrite a newer one.
fn expect_stored(transaction: &Transaction<'_>, expected: &Operation) -> Result<(), StoreError> {
    match stored(transaction, expected.id)? {
        Some(found) if &found == expected => Ok(()),
        Some(_) => Err(StoreError::Conflict(format!(
            "operation {} was changed",
            expected.id.0
        ))),
        None => Err(StoreError::Conflict(format!(
            "operation {} no longer exists",
            expected.id.0
        ))),
    }
}

fn write(transaction: &Transaction<'_>, change: &Change) -> Result<(), StoreError> {
    match change {
        Change::Insert { op } => {
            transaction.execute(
                "INSERT INTO operation (id, asset_id, kind, anchor, start_us, end_us, params,
                                        origin, state, pinned, confidence, revision)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    op.id.0,
                    asset_of(op),
                    enum_text(&op.kind)?,
                    serde_json::to_string(&op.anchor)?,
                    op.range.start.0,
                    op.range.end.0,
                    serde_json::to_string(&op.params)?,
                    serde_json::to_string(&op.origin)?,
                    enum_text(&op.state)?,
                    op.pinned,
                    op.confidence.map(f64::from),
                    i64::try_from(op.revision).unwrap_or(i64::MAX),
                ],
            )?;
        }
        Change::Delete { op } => {
            expect_stored(transaction, op)?;
            transaction.execute("DELETE FROM operation WHERE id = ?1", params![op.id.0])?;
        }
        Change::Update { before, after } => {
            if before.id != after.id {
                return Err(StoreError::Conflict(
                    "an update cannot change the id of an operation".into(),
                ));
            }
            expect_stored(transaction, before)?;
            transaction.execute(
                "UPDATE operation
                 SET asset_id = ?2, kind = ?3, anchor = ?4, start_us = ?5, end_us = ?6,
                     params = ?7, origin = ?8, state = ?9, pinned = ?10, confidence = ?11,
                     revision = ?12
                 WHERE id = ?1",
                params![
                    after.id.0,
                    asset_of(after),
                    enum_text(&after.kind)?,
                    serde_json::to_string(&after.anchor)?,
                    after.range.start.0,
                    after.range.end.0,
                    serde_json::to_string(&after.params)?,
                    serde_json::to_string(&after.origin)?,
                    enum_text(&after.state)?,
                    after.pinned,
                    after.confidence.map(f64::from),
                    i64::try_from(after.revision).unwrap_or(i64::MAX),
                ],
            )?;
        }
        Change::Transcript {
            asset_id,
            before,
            after,
        } => write_transcript(transaction, *asset_id, before.as_ref(), after.as_ref())?,
        Change::Word { before, after } => write_word(transaction, before, after)?,
    }
    Ok(())
}

fn current_revision(transaction: &Transaction<'_>) -> Result<u64, StoreError> {
    let revision: i64 =
        transaction.query_row("SELECT revision FROM edit_state", [], |row| row.get(0))?;
    Ok(u64::try_from(revision).unwrap_or(0))
}

/// Every change of state, undo and redo included, gets a new revision, so a
/// task can tell whether the project moved while it worked.
fn bump_revision(transaction: &Transaction<'_>) -> Result<u64, StoreError> {
    let next = current_revision(transaction)? + 1;
    transaction.execute(
        "UPDATE edit_state SET revision = ?1",
        params![i64::try_from(next).unwrap_or(i64::MAX)],
    )?;
    Ok(next)
}

fn command_info(row: &Row<'_>) -> rusqlite::Result<(CommandInfo, String, String)> {
    let revision: i64 = row.get(2)?;
    Ok((
        CommandInfo {
            id: row.get(0)?,
            kind: row.get(1)?,
            revision: u64::try_from(revision).unwrap_or(0),
        },
        row.get(3)?,
        row.get(4)?,
    ))
}

const NEXT_UNDO: &str = "SELECT id, kind, revision, payload, inverse FROM command
                         WHERE undone = 0 ORDER BY id DESC LIMIT 1";
const NEXT_REDO: &str = "SELECT id, kind, revision, payload, inverse FROM command
                         WHERE undone = 1 ORDER BY id ASC LIMIT 1";

impl ProjectStore {
    /// Revision of the project: grows by one with every command, undo and redo.
    pub fn revision(&self) -> Result<u64, StoreError> {
        let revision: i64 = self
            .conn
            .query_row("SELECT revision FROM edit_state", [], |row| row.get(0))?;
        Ok(u64::try_from(revision).unwrap_or(0))
    }

    /// The operations of one asset, or of the whole project, ordered by
    /// start time and then by id.
    pub fn operations(&self, asset: Option<AssetId>) -> Result<Vec<Operation>, StoreError> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT {OPERATION_COLUMNS} FROM operation
             WHERE ?1 IS NULL OR asset_id = ?1
             ORDER BY start_us, id"
        ))?;
        let rows = statement.query_map(params![asset.map(|asset| asset.0)], read_row)?;
        rows.map(|row| operation_from(row?)).collect()
    }

    /// Applies `changes` as one command and puts it on the undo stack. What
    /// could be redone before is discarded. Nothing is stored when `changes`
    /// is empty.
    ///
    /// Fails with [`StoreError::Conflict`], changing nothing, if an operation
    /// to update or delete is not in the project exactly as given.
    pub fn apply(&mut self, kind: &str, changes: Vec<Change>) -> Result<Applied, StoreError> {
        let transaction = self.conn.transaction()?;
        if changes.is_empty() {
            return Ok(Applied {
                revision: current_revision(&transaction)?,
                changes,
            });
        }
        let revision = bump_revision(&transaction)?;
        let mut next_id: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(id), 0) + 1 FROM operation",
            [],
            |row| row.get(0),
        )?;
        let mut next_word = next_word_id(&transaction)?;

        let mut applied = Vec::with_capacity(changes.len());
        for change in changes {
            let change = match change {
                Change::Insert { mut op } => {
                    if op.id.0 == 0 {
                        op.id = OpId(next_id);
                    }
                    next_id = next_id.max(op.id.0 + 1);
                    op.revision = revision;
                    Change::Insert { op }
                }
                Change::Update { before, mut after } => {
                    after.revision = revision;
                    Change::Update { before, after }
                }
                Change::Transcript {
                    asset_id,
                    before,
                    mut after,
                } => {
                    if let Some(record) = after.as_mut() {
                        number_words(&mut record.words, &mut next_word);
                    }
                    Change::Transcript {
                        asset_id,
                        before,
                        after,
                    }
                }
                other @ (Change::Delete { .. } | Change::Word { .. }) => other,
            };
            write(&transaction, &change)?;
            applied.push(change);
        }

        let inverse: Vec<Change> = applied.iter().rev().map(Change::inverse).collect();
        transaction.execute("DELETE FROM command WHERE undone = 1", [])?;
        transaction.execute(
            "INSERT INTO command (revision, kind, payload, inverse, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                i64::try_from(revision).unwrap_or(i64::MAX),
                kind,
                serde_json::to_string(&applied)?,
                serde_json::to_string(&inverse)?,
                now_ms(),
            ],
        )?;
        transaction.commit()?;
        Ok(Applied {
            revision,
            changes: applied,
        })
    }

    /// What undo and redo would act on.
    pub fn undo_state(&self) -> Result<UndoState, StoreError> {
        let next = |sql: &str| -> Result<Option<CommandInfo>, StoreError> {
            Ok(self
                .conn
                .query_row(sql, [], command_info)
                .optional()?
                .map(|(info, _, _)| info))
        };
        Ok(UndoState {
            undo: next(NEXT_UNDO)?,
            redo: next(NEXT_REDO)?,
        })
    }

    /// The commands of the project, newest first, at most `limit` of them.
    /// A command that was undone and then replaced by a new one is gone: it
    /// can no longer be redone, so it is not part of the history.
    pub fn history(&self, limit: usize) -> Result<Vec<HistoryEntry>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT id, kind, revision, created_at_ms, undone FROM command
             ORDER BY id DESC LIMIT ?1",
        )?;
        let rows =
            statement.query_map(params![i64::try_from(limit).unwrap_or(i64::MAX)], |row| {
                let revision: i64 = row.get(2)?;
                Ok(HistoryEntry {
                    command: CommandInfo {
                        id: row.get(0)?,
                        kind: row.get(1)?,
                        revision: u64::try_from(revision).unwrap_or(0),
                    },
                    created_at_ms: row.get(3)?,
                    undone: row.get(4)?,
                })
            })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Reverts the last command that is still in effect. Returns it, or
    /// `None` when there is nothing to undo.
    pub fn undo(&mut self) -> Result<Option<CommandInfo>, StoreError> {
        self.replay(NEXT_UNDO, true)
    }

    /// Applies again the command undone last. Returns it, or `None` when
    /// there is nothing to redo.
    pub fn redo(&mut self) -> Result<Option<CommandInfo>, StoreError> {
        self.replay(NEXT_REDO, false)
    }

    fn replay(&mut self, select: &str, undo: bool) -> Result<Option<CommandInfo>, StoreError> {
        let transaction = self.conn.transaction()?;
        let Some((info, payload, inverse)) =
            transaction.query_row(select, [], command_info).optional()?
        else {
            return Ok(None);
        };
        let changes: Vec<Change> = serde_json::from_str(if undo { &inverse } else { &payload })?;
        for change in &changes {
            write(&transaction, change)?;
        }
        transaction.execute(
            "UPDATE command SET undone = ?2 WHERE id = ?1",
            params![info.id, undo],
        )?;
        bump_revision(&transaction)?;
        transaction.commit()?;
        Ok(Some(info))
    }

    /// Stores the outcome of an analysis, replacing the previous record of
    /// the same kind for the same asset.
    pub fn set_analysis(&self, record: &AnalysisRecord) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO analysis_record (asset_id, kind, algo_version, params_hash, cache_key, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (asset_id, kind) DO UPDATE
             SET algo_version = excluded.algo_version, params_hash = excluded.params_hash,
                 cache_key = excluded.cache_key, status = excluded.status",
            params![
                record.asset_id.0,
                record.kind.as_str(),
                record.algo_version,
                record.params_hash,
                record.cache_key,
                enum_text(&record.status)?,
            ],
        )?;
        Ok(())
    }

    /// The analysis records of one asset, ordered by kind.
    pub fn analyses(&self, asset: AssetId) -> Result<Vec<AnalysisRecord>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT kind, algo_version, params_hash, cache_key, status
             FROM analysis_record WHERE asset_id = ?1 ORDER BY kind",
        )?;
        let rows = statement.query_map(params![asset.0], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, u32>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;
        let mut records = Vec::new();
        for row in rows {
            let (kind, algo_version, params_hash, cache_key, status) = row?;
            records.push(AnalysisRecord {
                asset_id: asset,
                kind: enum_from_text::<AnalysisKind>(kind)?,
                algo_version,
                params_hash,
                cache_key,
                status: enum_from_text::<AnalysisStatus>(status)?,
            });
        }
        Ok(records)
    }
}
