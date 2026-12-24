//! Where the program keeps its files.

use std::path::{Path, PathBuf};

use claunch1ms_core::store::FILE_NAME;

/// The folder of the program: relative paths in the config start here, so
/// it can be carried around with other programs beside it.
pub fn base() -> PathBuf {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)).unwrap_or_default()
}

/// The folder of the config and everything beside it: `config` next to the
/// executable, or `%APPDATA%\claunch1ms` where that cannot be written.
pub fn dir() -> PathBuf {
    let beside = base().join("config");
    if beside.join(FILE_NAME).exists() || is_writable(&beside) {
        return beside;
    }
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("claunch1ms")
}

fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(".write-test");
    let written = std::fs::create_dir_all(dir).is_ok() && std::fs::write(&probe, "").is_ok();
    let _ = std::fs::remove_file(&probe);
    written
}
