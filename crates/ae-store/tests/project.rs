//! Project file behaviour: round trip, backups, wrong files and a real crash.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ae_core::media::{AudioStream, MediaFlags, MediaInfo, VideoStream};
use ae_core::project::{ProxyRef, VoiceChoice};
use ae_core::time::{Micros, Rational};
use ae_store::{NewAsset, ProjectStore, StoreError, BACKUPS_KEPT};

/// Set for the child process of the crash test.
const CRASH_DB_VAR: &str = "AE_STORE_CRASH_DB";

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("project")
        .join(test)
        .join("ação e projetos");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("meu projeto.autoedit")
}

fn info() -> MediaInfo {
    MediaInfo {
        container: "mov,mp4,m4a,3gp,3g2,mj2".into(),
        duration: Micros(44_333_333),
        start_time: Micros(21_333),
        size_bytes: 16_000_000,
        video: Some(VideoStream {
            index: 0,
            codec: "h264".into(),
            width: 1280,
            height: 720,
            pix_fmt: Some("yuv420p".into()),
            frame_rate: Rational::new(30_000, 1_001).ok(),
            avg_frame_rate: Rational::new(30_000, 1_001).ok(),
            color_transfer: None,
            color_primaries: None,
            color_space: None,
            color_range: None,
            rotation: 90,
            dolby_vision: false,
            duration: None,
        }),
        audio: vec![AudioStream {
            index: 1,
            codec: "aac".into(),
            sample_rate: 48_000,
            channels: 2,
            language: Some("por".into()),
        }],
    }
}

fn new_asset<'a>(path: &'a str, probe: &'a MediaInfo) -> NewAsset<'a> {
    NewAsset {
        original_path: path,
        fast_hash: "abc123",
        probe,
        flags: probe.stream_flags(),
    }
}

#[test]
fn closing_and_reopening_restores_everything() {
    let path = scratch("round_trip");
    let probe = info();
    let (project, first, second) = {
        let store = ProjectStore::create(&path, "Vídeo de terça", "0.1.0").unwrap();
        let first = store
            .add_asset(new_asset("C:/vídeos/ação.mp4", &probe))
            .unwrap();
        let second = store
            .add_asset(new_asset("C:/vídeos/b.mp4", &probe))
            .unwrap();
        let proxy = ProxyRef {
            cache_key: "k1".into(),
            width: 1280,
            height: 720,
        };
        assert!(store.set_proxy(second.id, Some(&proxy)).unwrap());
        (store.project().unwrap(), first, second)
    };

    let store = ProjectStore::open(&path).unwrap();
    assert_eq!(store.project().unwrap(), project);
    assert_eq!(project.name, "Vídeo de terça");
    assert_eq!(project.schema_version, 3);

    let assets = store.assets().unwrap();
    assert_eq!(assets.len(), 2);
    assert_eq!(assets[0], first);
    assert_eq!(assets[0].offset, Micros(21_333));
    assert_eq!(
        assets[0].flags,
        MediaFlags {
            rotation: 90,
            ..MediaFlags::default()
        }
    );
    assert_eq!(assets[1].id, second.id);
    assert_eq!(assets[1].proxy.as_ref().unwrap().cache_key, "k1");

    assert!(store.set_proxy(second.id, None).unwrap());
    assert_eq!(store.assets().unwrap()[1].proxy, None);
    assert!(!store
        .set_proxy(ae_core::project::AssetId(999), None)
        .unwrap());
}

#[test]
fn a_renamed_project_keeps_its_new_name_after_reopening() {
    let path = scratch("rename");
    let store = ProjectStore::create(&path, "Rascunho", "test").unwrap();
    store.rename("Entrevista com a Ana — versão 2").unwrap();
    drop(store);
    let store = ProjectStore::open(&path).unwrap();
    assert_eq!(
        store.project().unwrap().name,
        "Entrevista com a Ana — versão 2"
    );
    // The file keeps its own name.
    assert!(path.is_file());
}

#[test]
fn a_new_project_passes_the_full_check() {
    let path = scratch("integrity");
    let store = ProjectStore::create(&path, "Íntegro", "0.1.0").unwrap();
    store
        .add_asset(new_asset("C:/vídeos/ação.mp4", &info()))
        .unwrap();
    assert_eq!(store.integrity_check().unwrap(), "ok");
}

#[test]
fn create_never_overwrites() {
    let path = scratch("no_overwrite");
    std::fs::write(&path, b"algo importante").unwrap();
    assert!(matches!(
        ProjectStore::create(&path, "x", "0.1.0"),
        Err(StoreError::AlreadyExists(_))
    ));
    assert_eq!(std::fs::read(&path).unwrap(), b"algo importante");
}

#[test]
fn refuses_files_that_are_not_projects() {
    let path = scratch("not_a_project");
    std::fs::write(
        &path,
        b"isto nao e um banco de dados, e so um texto longo o bastante",
    )
    .unwrap();
    assert!(matches!(
        ProjectStore::open(&path),
        Err(StoreError::NotAProject)
    ));

    // A valid SQLite database made by something else.
    let other = path.with_file_name("outro.db");
    rusqlite::Connection::open(&other)
        .unwrap()
        .execute_batch("CREATE TABLE t (x)")
        .unwrap();
    assert!(matches!(
        ProjectStore::open(&other),
        Err(StoreError::NotAProject)
    ));

    assert!(ProjectStore::open(&path.with_file_name("não existe.autoedit")).is_err());
}

#[test]
fn refuses_projects_from_a_newer_version() {
    let path = scratch("newer");
    drop(ProjectStore::create(&path, "x", "9.0.0").unwrap());
    rusqlite::Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    assert!(matches!(
        ProjectStore::open(&path),
        Err(StoreError::NewerSchema {
            found: 99,
            supported: 3
        })
    ));
}

#[test]
fn opening_keeps_the_last_backups() {
    let path = scratch("backups");
    let probe = info();
    drop(ProjectStore::create(&path, "x", "0.1.0").unwrap());
    for round in 0..BACKUPS_KEPT + 3 {
        let store = ProjectStore::open(&path).unwrap();
        store
            .add_asset(new_asset(&format!("C:/v/{round}.mp4"), &probe))
            .unwrap();
        drop(store);
        // Backup names have millisecond resolution.
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    let dir = path.with_file_name("meu projeto.autoedit.backups");
    let mut backups: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    backups.sort();
    assert_eq!(backups.len(), BACKUPS_KEPT);

    // The newest backup is a project as it was when last opened: 7 assets.
    let restored = path.with_file_name("restaurado.autoedit");
    std::fs::copy(backups.last().unwrap(), &restored).unwrap();
    assert_eq!(
        ProjectStore::open(&restored)
            .unwrap()
            .assets()
            .unwrap()
            .len(),
        BACKUPS_KEPT + 2
    );
}

/// Not a test of its own: the body only runs in the child process that
/// `killing_the_process_does_not_corrupt_the_project` starts and kills.
#[test]
fn crash_child_writer() {
    let Some(path) = std::env::var_os(CRASH_DB_VAR) else {
        return;
    };
    let store = ProjectStore::open(Path::new(&path)).unwrap();
    let probe = info();
    let mut count = 0u64;
    loop {
        count += 1;
        store
            .add_asset(new_asset(&format!("C:/importação/{count}.mp4"), &probe))
            .unwrap();
        // Printed only after the commit returned.
        println!("committed {count}");
    }
}

#[test]
fn killing_the_process_does_not_corrupt_the_project() {
    let path = scratch("crash");
    drop(ProjectStore::create(&path, "Importação interrompida", "0.1.0").unwrap());

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "crash_child_writer",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CRASH_DB_VAR, &path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut confirmed = 0usize;
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        if let Some(count) = line.unwrap().strip_prefix("committed ") {
            confirmed = count.trim().parse().unwrap();
            if confirmed >= 25 {
                break;
            }
        }
    }
    // TerminateProcess in the middle of the import loop: no clean shutdown.
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(
        confirmed >= 25,
        "the child only confirmed {confirmed} commits"
    );

    // `open` runs SQLite's recovery and the integrity check.
    let store = ProjectStore::open(&path).unwrap();
    assert_eq!(store.project().unwrap().name, "Importação interrompida");
    let assets = store.assets().unwrap();
    // Every commit the child reported is there; it may have managed a few more.
    assert!(
        assets.len() >= confirmed,
        "{} assets, {confirmed} confirmed",
        assets.len()
    );
    for (index, asset) in assets.iter().enumerate() {
        assert_eq!(
            asset.original_path,
            format!("C:/importação/{}.mp4", index + 1)
        );
        assert_eq!(asset.probe, info());
    }
    // And the project still accepts writes.
    store
        .add_asset(new_asset("C:/depois.mp4", &info()))
        .unwrap();
}

#[test]
fn a_project_of_the_previous_version_is_migrated_and_keeps_its_data() {
    let path = scratch("migrate");
    let probe = info();
    {
        let store = ProjectStore::create(&path, "Antigo", "0.1.0").unwrap();
        store
            .add_asset(new_asset("C:/vídeos/ação.mp4", &probe))
            .unwrap();
    }
    // What Sprint 2 left behind: schema 2, without the tables of the transcripts.
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(
        "DROP TABLE word; DROP TABLE transcript; DROP TABLE setting;
         ALTER TABLE media_asset DROP COLUMN voice_choice;",
    )
    .unwrap();
    conn.pragma_update(None, "user_version", 2).unwrap();
    drop(conn);

    let store = ProjectStore::open(&path).unwrap();
    assert_eq!(store.project().unwrap().schema_version, 3);
    let assets = store.assets().unwrap();
    assert_eq!(assets.len(), 1);
    // The voice track of an asset that was already there stays as it was.
    assert_eq!(assets[0].voice_choice, VoiceChoice::Detected);
    assert!(store.words(assets[0].id).unwrap().is_empty());
    assert_eq!(store.transcript_info(assets[0].id).unwrap(), None);
    assert_eq!(store.setting("glossary").unwrap(), None);
    drop(store);

    // The backup taken on opening holds the project as it was, before migrating.
    let mut name = path.file_name().unwrap().to_os_string();
    name.push(".backups");
    let mut backups: Vec<PathBuf> = std::fs::read_dir(path.with_file_name(name))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    backups.sort();
    let oldest = rusqlite::Connection::open(&backups[0]).unwrap();
    let version: u32 = oldest
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 2);
}

#[test]
fn the_voice_track_is_looked_for_only_when_there_are_several() {
    let path = scratch("voice");
    let mut two = info();
    two.audio.push(AudioStream {
        index: 2,
        codec: "aac".into(),
        sample_rate: 48_000,
        channels: 1,
        language: None,
    });
    let one = info();
    let store = ProjectStore::create(&path, "Voz", "0.1.0").unwrap();
    let single = store
        .add_asset(new_asset("C:/vídeos/uma.mp4", &one))
        .unwrap();
    let double = store
        .add_asset(new_asset("C:/vídeos/duas.mp4", &two))
        .unwrap();
    assert_eq!(single.voice_choice, VoiceChoice::Detected);
    assert_eq!(double.voice_choice, VoiceChoice::Pending);

    assert!(store
        .set_voice_track(double.id, 1, VoiceChoice::Detected)
        .unwrap());
    assert!(!store
        .set_voice_track(ae_core::project::AssetId(99), 0, VoiceChoice::User)
        .unwrap());
    drop(store);
    let store = ProjectStore::open(&path).unwrap();
    let assets = store.assets().unwrap();
    assert_eq!(
        (assets[0].voice_track, assets[0].voice_choice),
        (0, VoiceChoice::Detected)
    );
    assert_eq!(
        (assets[1].voice_track, assets[1].voice_choice),
        (1, VoiceChoice::Detected)
    );
    store
        .set_voice_track(double.id, 0, VoiceChoice::User)
        .unwrap();
    assert_eq!(store.assets().unwrap()[1].voice_choice, VoiceChoice::User);
}
