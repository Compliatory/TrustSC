//! `--verify-ui` compares only what an application declares, so the presence of a committed
//! `verification.json` beside every committed screen package is held here, without a GPU.

#[test]
fn every_committed_screen_package_has_a_verification_file() {
    let screens = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generated/screens");
    let mut seen = 0;
    for entry in std::fs::read_dir(&screens).expect("generated/screens") {
        let directory = entry.expect("directory entry").path();
        if directory.join("package.json").exists() {
            seen += 1;
            assert!(
                directory.join("verification.json").exists(),
                "{}: no verification.json; bake it with --verify-ui --locales=all --bake-verification",
                directory.display()
            );
        }
    }
    assert!(seen > 0);
}
