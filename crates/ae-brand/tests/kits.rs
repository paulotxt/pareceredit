//! Brand kits on disk and applied to a project (ADR 0022, items 14 to 19).

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_brand::{
    apply_kit, brand_of, check_brand, glossary_with, remove_kit, BrandError, KitFile, Kits,
};
use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::ops::{OpKind, Origin};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_store::{NewAsset, ProjectStore};
use ae_subtitles::Rgba;

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("marcas")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A logo and an opener made by FFmpeg, in a folder with accents: the
/// user's files, which must stay as they are.
fn user_files(dir: &Path) -> (PathBuf, PathBuf) {
    let folder = dir.join("arquivos do usuário");
    std::fs::create_dir_all(&folder).unwrap();
    let logo = folder.join("logo da marca.png");
    let intro = folder.join("abertura ação.mp4");
    let run = |args: &[&str], out: &Path| {
        let status = Command::new("ffmpeg")
            .args(["-v", "error", "-y"])
            .args(args)
            .arg(out)
            .status()
            .unwrap();
        assert!(status.success());
    };
    run(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=orange:s=200x80",
            "-frames:v",
            "1",
        ],
        &logo,
    );
    run(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=640x360:r=30:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-shortest",
            "-pix_fmt",
            "yuv420p",
        ],
        &intro,
    );
    (logo, intro)
}

fn project(dir: &Path) -> (ProjectStore, MediaAsset) {
    let store = ProjectStore::create(&dir.join("marca.autoedit"), "Marca", "test").unwrap();
    let info = MediaInfo {
        container: "mp4".into(),
        duration: Micros::from_millis(10_000),
        start_time: Micros::ZERO,
        size_bytes: 1,
        video: None,
        audio: Vec::new(),
    };
    let asset = store
        .add_asset(NewAsset {
            original_path: "C:\\vídeos\\aula.mp4",
            fast_hash: "hash",
            probe: &info,
            flags: MediaFlags::default(),
        })
        .unwrap();
    (store, asset)
}

#[test]
fn a_kit_keeps_copies_of_its_files_and_lists_by_name() {
    let dir = scratch("disco");
    let (logo, intro) = user_files(&dir);
    let logo_before = std::fs::read(&logo).unwrap();
    let kits = Kits::new(dir.join("brands"));
    assert!(kits.list().unwrap().is_empty());

    let kit = kits.create("Clínica Ação").unwrap();
    assert_eq!(kit.id, "clinica-acao");
    assert_eq!(kits.create("Clínica Ação").unwrap().id, "clinica-acao-2");
    let ffprobe = Path::new("ffprobe");
    let kit = kits.import(ffprobe, &kit.id, KitFile::Logo, &logo).unwrap();
    let kit = kits
        .import(ffprobe, &kit.id, KitFile::Intro, &intro)
        .unwrap();
    // A logo must be a picture and an opener a video.
    assert!(matches!(
        kits.import(ffprobe, &kit.id, KitFile::Logo, &intro),
        Err(BrandError::Invalid(_))
    ));
    assert!(matches!(
        kits.import(ffprobe, &kit.id, KitFile::Outro, &logo),
        Err(BrandError::Invalid(_))
    ));
    let folder = kits.folder(&kit.id).unwrap();
    assert!(folder.join("logo.png").is_file());
    assert!(folder.join("abertura.mp4").is_file());
    // The original is only read.
    assert_eq!(std::fs::read(&logo).unwrap(), logo_before);

    let mut edited = kit.clone();
    edited.glossary = vec![
        " ParecerEdit ".into(),
        "parecerEdit".into(),
        String::new(),
        "Ceuma".into(),
    ];
    edited.template.highlight = Some(Rgba(0x12, 0x34, 0x56, 255));
    edited.template.font_family = Some("Poppins".into());
    kits.save(&edited).unwrap();
    let loaded = kits.load(&kit.id).unwrap();
    assert_eq!(loaded.glossary, ["ParecerEdit", "Ceuma"]);
    let template = loaded.subtitle_template().unwrap();
    assert_eq!(template.style.font_family, "Poppins");
    assert_eq!(
        template.style.highlight.unwrap().color,
        Rgba(0x12, 0x34, 0x56, 255)
    );

    let names: Vec<_> = kits.list().unwrap().into_iter().map(|kit| kit.id).collect();
    assert_eq!(names, ["clinica-acao", "clinica-acao-2"]);
    // A path is never an id.
    assert!(kits.load("..\\outro").is_err());
    assert!(matches!(kits.load("sumiu"), Err(BrandError::KitMissing(_))));
    let without = kits.remove_file(&kit.id, KitFile::Intro).unwrap();
    assert_eq!(without.intro, None);
    assert!(!folder.join("abertura.mp4").exists());
    kits.delete("clinica-acao-2").unwrap();
    assert_eq!(kits.list().unwrap().len(), 1);
    // A broken kit is an error that names it, not a gap in the list.
    std::fs::write(folder.join("kit.json"), "{").unwrap();
    assert!(matches!(kits.list(), Err(BrandError::Corrupt { .. })));
}

#[test]
fn applying_a_kit_is_one_command_that_undo_takes_back() {
    let dir = scratch("aplicar");
    let (logo, intro) = user_files(&dir);
    let kits = Kits::new(dir.join("brands"));
    let ffprobe = Path::new("ffprobe");
    let kit = kits.create("Estúdio").unwrap();
    kits.import(ffprobe, &kit.id, KitFile::Logo, &logo).unwrap();
    let mut kit = kits
        .import(ffprobe, &kit.id, KitFile::Intro, &intro)
        .unwrap();
    kit.glossary = vec!["Ceuma".into(), "Estúdio".into()];
    kits.save(&kit).unwrap();
    let (mut store, asset) = project(&dir);

    apply_kit(&mut store, &asset, &kits, ffprobe, &kit.id).unwrap();
    let ops = store.operations(Some(asset.id)).unwrap();
    let count = |kind| ops.iter().filter(|op| op.kind == kind).count();
    assert_eq!(
        (
            count(OpKind::Brand),
            count(OpKind::Overlay),
            count(OpKind::CaptionStyle)
        ),
        (1, 1, 1)
    );
    assert!(ops.iter().all(|op| op.origin == Origin::Manual));
    let brand = brand_of(&ops).unwrap().unwrap();
    assert_eq!(brand.kit_name, "Estúdio");
    let opener = brand.intro.clone().unwrap();
    assert!(Path::new(&opener.path).starts_with(kits.folder(&kit.id).unwrap()));
    assert!((opener.duration_us - 2_000_000).abs() < 100_000);
    check_brand(&brand).unwrap();
    assert_eq!(
        glossary_with(&["ceuma".into(), "Aula".into()], Some(&brand)),
        ["ceuma", "Aula", "Estúdio"]
    );

    // Again: the kit replaces itself, it does not pile up.
    apply_kit(&mut store, &asset, &kits, ffprobe, &kit.id).unwrap();
    let ops = store.operations(Some(asset.id)).unwrap();
    assert_eq!(
        ops.iter().filter(|op| op.kind == OpKind::Overlay).count(),
        1
    );
    assert_eq!(ops.iter().filter(|op| op.kind == OpKind::Brand).count(), 1);

    store.undo().unwrap();
    store.undo().unwrap();
    let ops = store.operations(Some(asset.id)).unwrap();
    assert!(ops.is_empty(), "{ops:?}");

    store.redo().unwrap();
    remove_kit(&mut store, &asset).unwrap();
    let ops = store.operations(Some(asset.id)).unwrap();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].kind, OpKind::CaptionStyle);

    // A deleted kit is named when the video is exported.
    store.undo().unwrap();
    kits.delete(&kit.id).unwrap();
    let brand = brand_of(&store.operations(Some(asset.id)).unwrap())
        .unwrap()
        .unwrap();
    let error = check_brand(&brand).unwrap_err();
    assert!(matches!(error, BrandError::KitMissing(ref name) if name == "Estúdio"));
}
