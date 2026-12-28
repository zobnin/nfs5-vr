//! Case-insensitive file lookup: the original's data mixes cases (`Boxster25.spl` for the
//! `boxster25` sim, `Coastal_Audio.scn`, …) and was made for Windows; Linux file systems are
//! case-sensitive, so a name built from data must be resolved against the directory listing.

use std::path::{Path, PathBuf};

/// Use the spelling on disk for a required file, keeping the requested
/// path for the I/O error when the file is missing.
pub fn resolve_file(dir: &Path, name: &str) -> PathBuf {
    find_file(dir, name).unwrap_or_else(|| dir.join(name))
}

/// `dir/name` when it exists with exactly that spelling, else the directory entry whose name
/// equals `name` ignoring ASCII case.
pub fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    let rd = std::fs::read_dir(dir).ok()?;
    rd.flatten().map(|e| e.path()).find(|p| p.file_name().and_then(|n| n.to_str()).map(|n| n.eq_ignore_ascii_case(name)).unwrap_or(false))
}
