//! The colour of a video in a real project (ADR 0020, item 18): importing
//! a `.cube` file, the `Lut` operation, its checks and undo, and a LUT
//! that is gone.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::time::Micros;
use ae_frame::colour::{import_lut, load_lut, read_colour, set_colour};
use ae_frame::{ColourParams, FrameError};
use ae_store::{NewAsset, ProjectStore};

fn dir(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("cor do projeto")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn project(dir: &Path) -> (ProjectStore, ae_core::project::MediaAsset) {
    let store = ProjectStore::create(&dir.join("ação.autoedit"), "Cor", "test").unwrap();
    let info = MediaInfo {
        container: "mp4".into(),
        duration: Micros(60_000_000),
        start_time: Micros::ZERO,
        size_bytes: 1,
        video: None,
        audio: Vec::new(),
    };
    let asset = store
        .add_asset(NewAsset {
            original_path: "C:\\vídeos\\fala.mp4",
            fast_hash: "hash",
            probe: &info,
            flags: MediaFlags::default(),
        })
        .unwrap();
    (store, asset)
}

const WARM: &str = "TITLE \"Quente\"\nLUT_3D_SIZE 2\n\
    0.1 0 0\n1 0 0\n0.1 1 0\n1 1 0\n0.1 0 0.9\n1 0 0.9\n0.1 1 0.9\n1 1 0.9\n";

#[test]
fn a_lut_is_imported_by_its_content_and_the_original_only_read() {
    let dir = dir("importar");
    let original = dir.join("minha LUT.cube");
    std::fs::write(&original, WARM).unwrap();
    let folder = dir.join("luts");
    let lut = import_lut(&original, &folder).unwrap();
    assert_eq!(lut.title, "Quente");
    assert_eq!(lut.size, 2);
    assert_eq!(lut.sha256.len(), 64);
    assert!(folder.join(format!("{}.cube", lut.sha256)).exists());
    assert_eq!(std::fs::read_to_string(&original).unwrap(), WARM);
    // The same content again is the same LUT.
    assert_eq!(import_lut(&original, &folder).unwrap(), lut);
    assert_eq!(load_lut(&folder, &lut).unwrap().size, 2);

    // A broken file is not imported, and says where it breaks.
    let broken = dir.join("quebrada.cube");
    std::fs::write(&broken, "LUT_3D_SIZE 2\n0 0 0\n0 zero 0\n").unwrap();
    let error = import_lut(&broken, &folder).unwrap_err();
    assert!(error.to_string().contains("line 3"), "{error}");

    // A LUT that is gone names itself.
    std::fs::remove_file(folder.join(format!("{}.cube", lut.sha256))).unwrap();
    let error = load_lut(&folder, &lut).unwrap_err();
    assert!(matches!(error, FrameError::LutMissing(ref title) if title == "Quente"));
    assert!(error.to_string().contains("\"Quente\""), "{error}");
}

#[test]
fn the_colour_is_set_checked_removed_and_undone() {
    let dir = dir("operacao");
    let (mut store, asset) = project(&dir);
    let read =
        |store: &ProjectStore| read_colour(&store.operations(Some(asset.id)).unwrap()).unwrap();
    assert_eq!(read(&store), None);

    let warm = ColourParams {
        saturation: 130.0,
        ..ColourParams::default()
    };
    set_colour(&mut store, &asset, Some(warm.clone())).unwrap();
    assert_eq!(read(&store), Some(warm.clone()));
    let brighter = ColourParams {
        exposure: 0.5,
        ..warm.clone()
    };
    set_colour(&mut store, &asset, Some(brighter.clone())).unwrap();
    assert_eq!(read(&store), Some(brighter));
    assert_eq!(
        store.operations(Some(asset.id)).unwrap().len(),
        1,
        "one operation"
    );

    // Out of range is refused, never clamped.
    let too_much = ColourParams {
        exposure: 3.0,
        ..ColourParams::default()
    };
    assert!(matches!(
        set_colour(&mut store, &asset, Some(too_much)),
        Err(FrameError::Invalid(_))
    ));

    store.undo().unwrap();
    assert_eq!(read(&store), Some(warm));
    set_colour(&mut store, &asset, None).unwrap();
    assert_eq!(read(&store), None);
    assert!(matches!(
        set_colour(&mut store, &asset, None),
        Err(FrameError::Invalid(_))
    ));
}

#[test]
fn the_preview_table_holds_the_numbers_the_export_reads() {
    let dir = dir("tabela da prévia");
    let params = ColourParams {
        exposure: 0.5,
        contrast: 20.0,
        saturation: 130.0,
        ..ColourParams::default()
    };
    let binary = ae_frame::colour::grid_binary_file(&dir, &params, None).unwrap();
    let text = ae_frame::colour::grid_file(&dir, &params, None).unwrap();
    let cube = ae_frame::colour::parse_cube(&std::fs::read_to_string(&text).unwrap()).unwrap();
    let bytes = std::fs::read(&binary).unwrap();
    let n = ae_frame::colour::GRID_SIZE;
    assert_eq!(cube.size, n);
    assert_eq!(bytes.len(), n * n * n * 3 * 4);
    for (index, point) in cube.data.iter().enumerate() {
        for (channel, value) in point.iter().enumerate() {
            let at = (index * 3 + channel) * 4;
            let read = f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
            assert_eq!(read, *value as f32, "point {index}, channel {channel}");
        }
    }
    // Written once: a second call finds the same file.
    assert_eq!(
        ae_frame::colour::grid_binary_file(&dir, &params, None).unwrap(),
        binary
    );
}
