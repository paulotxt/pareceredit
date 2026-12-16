//! The project file: one SQLite database in WAL mode
//! (docs/ESPECIFICACAO.md section 5).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::project::{AssetId, MediaAsset, Project, ProxyRef, VoiceChoice};
use ae_core::time::Micros;
use rusqlite::{params, Connection, ErrorCode, OpenFlags, OptionalExtension};
use thiserror::Error;

/// Marks a SQLite file as a ParecerEdit project ("PEdt").
const APPLICATION_ID: i32 = 0x5045_6474;

/// Backups kept next to the project; the oldest are deleted.
pub const BACKUPS_KEPT: usize = 5;

/// Schema changes, applied in order. `PRAGMA user_version` counts how many
/// have run. Never edit an entry that has shipped: append a new one.
const MIGRATIONS: &[&str] = &[
    "
    CREATE TABLE project (
        id            TEXT    NOT NULL PRIMARY KEY,
        name          TEXT    NOT NULL,
        app_version   TEXT    NOT NULL,
        created_at_ms INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE media_asset (
        id            INTEGER PRIMARY KEY AUTOINCREMENT,
        original_path TEXT    NOT NULL,
        fast_hash     TEXT    NOT NULL,
        probe         TEXT    NOT NULL,
        offset_us     INTEGER NOT NULL,
        flags         TEXT    NOT NULL,
        voice_track   INTEGER NOT NULL,
        proxy         TEXT
    ) STRICT;
    CREATE INDEX media_asset_fast_hash ON media_asset (fast_hash);
",
    "
    CREATE TABLE operation (
        id         INTEGER PRIMARY KEY,
        asset_id   INTEGER REFERENCES media_asset (id),
        kind       TEXT    NOT NULL,
        anchor     TEXT    NOT NULL,
        start_us   INTEGER NOT NULL,
        end_us     INTEGER NOT NULL,
        params     TEXT    NOT NULL,
        origin     TEXT    NOT NULL,
        state      TEXT    NOT NULL,
        pinned     INTEGER NOT NULL,
        confidence REAL,
        revision   INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX operation_asset ON operation (asset_id, start_us);
    CREATE TABLE command (
        id            INTEGER PRIMARY KEY AUTOINCREMENT,
        revision      INTEGER NOT NULL,
        kind          TEXT    NOT NULL,
        payload       TEXT    NOT NULL,
        inverse       TEXT    NOT NULL,
        created_at_ms INTEGER NOT NULL,
        undone        INTEGER NOT NULL DEFAULT 0
    ) STRICT;
    CREATE TABLE edit_state (
        id       INTEGER PRIMARY KEY CHECK (id = 1),
        revision INTEGER NOT NULL
    ) STRICT;
    INSERT INTO edit_state (id, revision) VALUES (1, 0);
    CREATE TABLE analysis_record (
        asset_id     INTEGER NOT NULL REFERENCES media_asset (id),
        kind         TEXT    NOT NULL,
        algo_version INTEGER NOT NULL,
        params_hash  TEXT    NOT NULL,
        cache_key    TEXT    NOT NULL,
        status       TEXT    NOT NULL,
        PRIMARY KEY (asset_id, kind)
    ) STRICT;
",
    "
    CREATE TABLE transcript (
        asset_id  INTEGER NOT NULL PRIMARY KEY REFERENCES media_asset (id),
        model     TEXT    NOT NULL,
        language  TEXT    NOT NULL,
        cache_key TEXT    NOT NULL
    ) STRICT;
    CREATE TABLE word (
        id         INTEGER PRIMARY KEY,
        asset_id   INTEGER NOT NULL REFERENCES media_asset (id),
        text       TEXT    NOT NULL,
        heard      TEXT    NOT NULL,
        start_us   INTEGER NOT NULL,
        end_us     INTEGER NOT NULL,
        confidence REAL    NOT NULL,
        speaker    INTEGER,
        filler     INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX word_asset ON word (asset_id, start_us);
    CREATE TABLE setting (
        key   TEXT NOT NULL PRIMARY KEY,
        value TEXT NOT NULL
    ) STRICT;
    ALTER TABLE media_asset ADD COLUMN voice_choice TEXT NOT NULL DEFAULT 'detected';
",
];

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("stored data is not valid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("a file already exists at {0}")]
    AlreadyExists(PathBuf),
    #[error("the file is not a ParecerEdit project")]
    NotAProject,
    #[error("the project file is damaged: {0}")]
    Corrupt(String),
    #[error("the project changed since this edit was prepared: {0}")]
    Conflict(String),
    #[error("the project was saved by a newer version (schema {found}, this version reads up to {supported})")]
    NewerSchema { found: u32, supported: u32 },
}

/// Data of an asset about to be added to a project.
#[derive(Debug, Clone, Copy)]
pub struct NewAsset<'a> {
    pub original_path: &'a str,
    pub fast_hash: &'a str,
    pub probe: &'a MediaInfo,
    pub flags: MediaFlags,
}

/// An open project file. Every method that changes data commits before it
/// returns, so there is no separate "save".
pub struct ProjectStore {
    pub(crate) conn: Connection,
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

fn not_a_project(error: rusqlite::Error) -> StoreError {
    match error.sqlite_error_code() {
        Some(ErrorCode::NotADatabase) => StoreError::NotAProject,
        _ => StoreError::Sqlite(error),
    }
}

fn configure(conn: &Connection) -> Result<(), StoreError> {
    // WAL with FULL: a committed change survives the app being killed and a
    // power cut. Commits happen once per user command, so the cost is small.
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(not_a_project)?;
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(())
}

fn schema_version(conn: &Connection) -> Result<u32, StoreError> {
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(not_a_project)
}

/// The schema version this build writes: a project with a higher
/// `user_version` is refused, a lower one is migrated up to it.
pub const SCHEMA_VERSION: u32 = MIGRATIONS.len() as u32;

fn migrate(conn: &mut Connection) -> Result<(), StoreError> {
    let supported = SCHEMA_VERSION;
    let found = schema_version(conn)?;
    if found > supported {
        return Err(StoreError::NewerSchema { found, supported });
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(found as usize) {
        // Schema change and version bump commit together or not at all.
        let transaction = conn.transaction()?;
        transaction.execute_batch(sql)?;
        transaction.pragma_update(None, "user_version", index as u32 + 1)?;
        transaction.commit()?;
    }
    Ok(())
}

/// Folder that holds the backups of the project at `path`.
fn backup_dir(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".backups");
    path.with_file_name(name)
}

/// Writes a consistent copy of the open database and deletes old copies.
fn backup(conn: &Connection, path: &Path) -> Result<(), StoreError> {
    let dir = backup_dir(path);
    std::fs::create_dir_all(&dir)?;
    // Zero-padded so the names sort by time.
    let target = dir.join(format!("{:020}.autoedit", now_ms()));
    if !target.exists() {
        let target = target.to_str().ok_or_else(|| {
            StoreError::Io(std::io::Error::other(
                "the backup path is not valid Unicode",
            ))
        })?;
        conn.execute("VACUUM INTO ?1", params![target])?;
    }

    let mut backups: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "autoedit")
        })
        .collect();
    backups.sort();
    let excess = backups.len().saturating_sub(BACKUPS_KEPT);
    for old in &backups[..excess] {
        std::fs::remove_file(old)?;
    }
    Ok(())
}

fn choice_text(choice: VoiceChoice) -> &'static str {
    match choice {
        VoiceChoice::Pending => "pending",
        VoiceChoice::Detected => "detected",
        VoiceChoice::User => "user",
    }
}

fn choice_from_text(text: &str) -> Result<VoiceChoice, StoreError> {
    match text {
        "pending" => Ok(VoiceChoice::Pending),
        "detected" => Ok(VoiceChoice::Detected),
        "user" => Ok(VoiceChoice::User),
        other => Err(StoreError::Corrupt(format!(
            "unknown voice choice `{other}`"
        ))),
    }
}

impl ProjectStore {
    /// Creates a new project file. Fails if anything exists at `path`.
    pub fn create(path: &Path, name: &str, app_version: &str) -> Result<Self, StoreError> {
        if path.exists() {
            return Err(StoreError::AlreadyExists(path.to_path_buf()));
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE;
        let mut conn = Connection::open_with_flags(path, flags)?;
        configure(&conn)?;
        conn.pragma_update(None, "application_id", APPLICATION_ID)?;
        migrate(&mut conn)?;

        let created_at_ms = now_ms();
        let seed = format!(
            "{name}\0{created_at_ms}\0{}\0{}",
            std::process::id(),
            path.display()
        );
        let id = blake3::hash(seed.as_bytes()).to_hex()[..32].to_owned();
        conn.execute(
            "INSERT INTO project (id, name, app_version, created_at_ms) VALUES (?1, ?2, ?3, ?4)",
            params![id, name, app_version, created_at_ms],
        )?;
        Ok(Self { conn })
    }

    /// Opens an existing project: recovers from a crash if needed, checks the
    /// file, stores a backup and applies pending migrations, in this order,
    /// so the backup always holds the data as it was before migrating.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let mut conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        configure(&conn)?;
        let application_id: i32 = conn
            .pragma_query_value(None, "application_id", |row| row.get(0))
            .map_err(not_a_project)?;
        if application_id != APPLICATION_ID {
            return Err(StoreError::NotAProject);
        }
        let found = schema_version(&conn)?;
        let supported = SCHEMA_VERSION;
        if found > supported {
            return Err(StoreError::NewerSchema { found, supported });
        }
        let check: String = conn.pragma_query_value(None, "quick_check", |row| row.get(0))?;
        if check != "ok" {
            return Err(StoreError::Corrupt(check));
        }
        backup(&conn, path)?;
        migrate(&mut conn)?;
        Ok(Self { conn })
    }

    /// The full SQLite check of the file (`PRAGMA integrity_check`): `ok`,
    /// or the problems found. Slower than the `quick_check` of `open`, which
    /// skips the indexes; for the crash measurements (ADR 0016, item 9).
    pub fn integrity_check(&self) -> Result<String, StoreError> {
        let mut statement = self.conn.prepare("PRAGMA integrity_check")?;
        let lines = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(lines.join("; "))
    }

    pub fn project(&self) -> Result<Project, StoreError> {
        let schema_version = schema_version(&self.conn)?;
        let project = self
            .conn
            .query_row(
                "SELECT id, name, app_version, created_at_ms FROM project",
                [],
                |row| {
                    Ok(Project {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        schema_version,
                        app_version: row.get(2)?,
                        created_at_ms: row.get(3)?,
                    })
                },
            )
            .optional()?;
        // A file killed between creation and the first insert has no row.
        project.ok_or_else(|| StoreError::Corrupt("the project record is missing".into()))
    }

    /// Gives the project another name. The file keeps its own name.
    pub fn rename(&self, name: &str) -> Result<(), StoreError> {
        let changed = self
            .conn
            .execute("UPDATE project SET name = ?1", params![name])?;
        if changed != 1 {
            return Err(StoreError::Corrupt("the project record is missing".into()));
        }
        Ok(())
    }

    /// Adds a media file to the project and returns it with its new id.
    pub fn add_asset(&self, new: NewAsset<'_>) -> Result<MediaAsset, StoreError> {
        let offset = new.probe.start_time;
        // With several tracks the voice is looked for; with one, it is there.
        let voice_choice = if new.probe.audio.len() > 1 {
            VoiceChoice::Pending
        } else {
            VoiceChoice::Detected
        };
        self.conn.execute(
            "INSERT INTO media_asset (original_path, fast_hash, probe, offset_us, flags, voice_track,
                                      voice_choice)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![
                new.original_path,
                new.fast_hash,
                serde_json::to_string(new.probe)?,
                offset.0,
                serde_json::to_string(&new.flags)?,
                choice_text(voice_choice),
            ],
        )?;
        Ok(MediaAsset {
            id: AssetId(self.conn.last_insert_rowid()),
            original_path: new.original_path.to_owned(),
            fast_hash: new.fast_hash.to_owned(),
            probe: new.probe.clone(),
            offset,
            flags: new.flags,
            voice_track: 0,
            voice_choice,
            proxy: None,
        })
    }

    /// Every asset of the project, in the order they were added.
    pub fn assets(&self) -> Result<Vec<MediaAsset>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT id, original_path, fast_hash, probe, offset_us, flags, voice_track, proxy,
                    voice_choice
             FROM media_asset ORDER BY id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, u32>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, String>(8)?,
            ))
        })?;
        let mut assets = Vec::new();
        for row in rows {
            let (id, original_path, fast_hash, probe, offset_us, flags, voice_track, proxy, choice) =
                row?;
            assets.push(MediaAsset {
                id: AssetId(id),
                original_path,
                fast_hash,
                probe: serde_json::from_str(&probe)?,
                offset: Micros(offset_us),
                flags: serde_json::from_str(&flags)?,
                voice_track,
                voice_choice: choice_from_text(&choice)?,
                proxy: proxy.as_deref().map(serde_json::from_str).transpose()?,
            });
        }
        Ok(assets)
    }

    /// Sets which audio track carries the voice, and how that was decided.
    /// Returns `false` when the asset does not exist.
    pub fn set_voice_track(
        &self,
        id: AssetId,
        track: u32,
        choice: VoiceChoice,
    ) -> Result<bool, StoreError> {
        let changed = self.conn.execute(
            "UPDATE media_asset SET voice_track = ?1, voice_choice = ?2 WHERE id = ?3",
            params![track, choice_text(choice), id.0],
        )?;
        Ok(changed == 1)
    }

    /// Records (or clears) the proxy of an asset. Returns `false` when the
    /// asset does not exist.
    pub fn set_proxy(&self, id: AssetId, proxy: Option<&ProxyRef>) -> Result<bool, StoreError> {
        let json = proxy.map(serde_json::to_string).transpose()?;
        let changed = self.conn.execute(
            "UPDATE media_asset SET proxy = ?1 WHERE id = ?2",
            params![json, id.0],
        )?;
        Ok(changed == 1)
    }
}
