#![cfg(all(
    feature = "legacy-postgres",
    any(target_os = "linux", target_os = "macos")
))]

use std::{fs, process::Command};

#[test]
fn existing_targets_are_never_reused_even_when_empty() {
    let root = tempfile::tempdir().unwrap();
    let dest = root.path().join("candidate");
    fs::create_dir(&dest).unwrap();
    for occupied in [false, true] {
        if occupied {
            fs::write(dest.join("keep"), "unchanged").unwrap();
        }
        let run = Command::new(env!("CARGO_BIN_EXE_easyapi-users"))
            .env_remove("EASYAPI_LEGACY_PG_URL")
            .args([
                "build-candidate",
                "missing.sqlite",
                "01933333-1111-7000-8000-000000000001",
            ])
            .arg(&dest)
            .arg("--include-admins")
            .output()
            .unwrap();
        assert!(!run.status.success());
        assert!(String::from_utf8_lossy(&run.stderr).contains("destination already exists"));
        assert_eq!(fs::read_dir(&dest).unwrap().count(), usize::from(occupied));
        if occupied {
            assert_eq!(fs::read(dest.join("keep")).unwrap(), b"unchanged");
        }
    }
}
