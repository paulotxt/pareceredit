//! Recently opened projects, kept in the configuration folder.

use std::path::Path;

use crate::dto::RecentProject;

const MAX_RECENT: usize = 10;

/// Reads the list. A missing or unreadable file is an empty list: losing the
/// shortcuts must never stop the app from starting.
pub fn load(file: &Path) -> Vec<RecentProject> {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// `list` with `entry` first, without older entries for the same file.
fn with_entry(mut list: Vec<RecentProject>, entry: RecentProject) -> Vec<RecentProject> {
    // Windows paths ignore case.
    let same = |other: &RecentProject| other.path.to_lowercase() == entry.path.to_lowercase();
    list.retain(|other| !same(other));
    list.insert(0, entry);
    list.truncate(MAX_RECENT);
    list
}

/// Puts `entry` at the top of the list stored in `file`.
pub fn remember(file: &Path, entry: RecentProject) -> std::io::Result<()> {
    let list = with_entry(load(file), entry);
    let json = serde_json::to_string_pretty(&list).map_err(std::io::Error::other)?;
    ae_media::write_atomically(file, |part| std::fs::write(part, json))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, at: u32) -> RecentProject {
        RecentProject {
            path: path.to_owned(),
            name: path.to_owned(),
            opened_at: at,
        }
    }

    #[test]
    fn newest_first_without_duplicates_and_capped() {
        let dir = std::env::temp_dir().join(format!("pareceredit-recent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("configuração").join("recent.json");
        assert!(load(&file).is_empty());

        for index in 0..12 {
            remember(&file, entry(&format!("C:/p/{index}.autoedit"), index)).unwrap();
        }
        remember(&file, entry("c:/P/5.autoedit", 99)).unwrap();
        let list = load(&file);
        assert_eq!(list.len(), 10);
        assert_eq!(list[0].opened_at, 99);
        assert_eq!(
            list.iter()
                .filter(|recent| recent.path.to_lowercase().ends_with("/5.autoedit"))
                .count(),
            1
        );
        assert_eq!(list[1].path, "C:/p/11.autoedit");

        std::fs::write(&file, "not json").unwrap();
        assert!(load(&file).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
