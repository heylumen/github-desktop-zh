//! Core library for GitHub Desktop Chinese localization on Windows.
//!
//! Runtime behavior is intentionally pure Rust and offline: file discovery,
//! dictionary verification, transactional apply/restore, updater control and
//! Copilot global instruction management all live here.

pub mod apply;
pub mod copilot;
pub mod dictionary;
pub mod operation;
pub mod paths;
pub mod updater;

pub use apply::{apply_version, restore};
pub use dictionary::{
    dictionary_file_path, dictionary_snapshot, import_local_dictionary,
    infer_dictionary_version_public, list_version_sources, list_versions, load_dictionary_manifest,
    validate_dictionaries,
};
pub use operation::OperationResult;
pub use paths::{
    autodetect_appdir, detect_version, expand_path, find_installs, inspect_install, sha256_file,
    InstallInfo, TARGETS,
};
pub use updater::{auto_update_disabled, find_update_exe, set_auto_update_disabled, update_state};

pub const APP_TITLE: &str = "GitHub Desktop 汉化工具";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUNDLED_DICTIONARY_LIMIT: usize = 1;

/// Prefer a previously selected installation, then auto-detect the newest one.
pub fn locate(preferred: Option<&str>) -> Option<String> {
    if let Some(path) = preferred.filter(|p| !p.is_empty()) {
        let info = inspect_install(path);
        if info.available() {
            if let Some(appdir) = info.appdir {
                return Some(appdir);
            }
        }
    }
    autodetect_appdir(&[])
}
