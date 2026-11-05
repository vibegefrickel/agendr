use super::*;
use crate::backend::eventkit::service_path::{
    installed_service_path, sibling_development_service_path,
};

#[test]
fn explicit_helper_path_wins_when_present() {
    let temp = tempfile::NamedTempFile::new().unwrap();
    assert_eq!(
        resolve_service(Some(temp.path())),
        Some(temp.path().to_path_buf())
    );
}

#[test]
fn homebrew_style_runtime_layout_resolves_to_the_sibling_libexec_helper() {
    let root = tempfile::tempdir().unwrap();
    let executable = root.path().join("bin/agendr");
    let helper = root.path().join("libexec/agendr/agendr-service");
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    fs::create_dir_all(helper.parent().unwrap()).unwrap();
    fs::write(&executable, "binary").unwrap();
    fs::write(&helper, "helper").unwrap();

    assert_eq!(installed_service_path(&executable), Some(helper));
}

#[test]
fn make_build_layout_resolves_to_the_release_binary_sibling_helper() {
    let root = tempfile::tempdir().unwrap();
    let executable = root.path().join("target/release/agendr");
    let helper = root.path().join("target/release/agendr-service");
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    fs::write(&executable, "binary").unwrap();
    fs::write(&helper, "helper").unwrap();

    assert_eq!(sibling_development_service_path(&executable), Some(helper));
}

#[test]
fn helper_search_paths_preserve_an_explicit_missing_path_for_diagnostics() {
    let configured = PathBuf::from("/missing/agendr-service");
    let paths = service_search_paths(Some(&configured));
    assert_eq!(paths.first(), Some(&configured));
}
