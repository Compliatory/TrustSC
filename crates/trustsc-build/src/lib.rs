#![forbid(unsafe_code)]

//! Build-script helper that wraps the MedUI DSL compiler (`trustsc-ui-dsl-authoring`) behind a
//! small, explicit builder, so an application's `build.rs` does not need to hand-roll
//! `OUT_DIR`/`rerun-if-changed` plumbing or resolve the standard text package itself.
//!
//! ```no_run
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     trustsc_build::MeduiScreen::new("hello_world.medui")
//!         .surface(800, 480)
//!         .compile()
//! }
//! ```
//!
//! Pair this with `trustsc::include_medui_screen!()` in the crate's `src/` to bring the generated
//! `medui_screen` module into scope with no manual imports.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use trustsc_ui_dsl_authoring::{
    CompileOptions, CompiledScreenSpec, ImagePackages, TextPackages, emit_screen_package_json,
};

mod model;
mod scenario;
mod static_text;
pub use model::ModelPackage;
pub use scenario::ScenarioSet;
pub use static_text::emit_static_text_package;

type DynError = Box<dyn std::error::Error>;

/// Builder for compiling one `.medui` file into the generated Rust module consumed by
/// `trustsc::include_medui_screen!()`.
pub struct MeduiScreen {
    file: PathBuf,
    surface_width: Option<u32>,
    surface_height: Option<u32>,
}

impl MeduiScreen {
    /// `file` is resolved relative to `CARGO_MANIFEST_DIR` of the calling build script.
    pub fn new(file: impl AsRef<Path>) -> Self {
        Self {
            file: file.as_ref().to_path_buf(),
            surface_width: None,
            surface_height: None,
        }
    }

    /// The layout viewport the DSL compiler resolves `Fill` dimensions against. Required before
    /// calling [`compile`](Self::compile) — there is no implicit default, since the surface size
    /// is a layout-affecting input that should be an explicit, reviewable choice.
    pub fn surface(mut self, width: u32, height: u32) -> Self {
        self.surface_width = Some(width);
        self.surface_height = Some(height);
        self
    }

    /// Parses, validates, and compiles the `.medui` file into
    /// `$OUT_DIR/trustsc_medui_screen.rs`, and emits `cargo:rerun-if-changed` for the source file.
    ///
    /// Fails when `generated/screens/<screen-id>/package.json`, next to the nearest `Cargo.lock`
    /// at or above `CARGO_MANIFEST_DIR`, exists and differs from what was just compiled.
    pub fn compile(self) -> Result<(), DynError> {
        let width = self
            .surface_width
            .ok_or("MeduiScreen: call .surface(width, height) before .compile()")?;
        let height = self
            .surface_height
            .ok_or("MeduiScreen: call .surface(width, height) before .compile()")?;

        let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
        let medui_path = manifest_dir.join(&self.file);
        let out_dir = PathBuf::from(env::var("OUT_DIR")?);
        let generated_path = out_dir.join("trustsc_medui_screen.rs");

        println!("cargo:rerun-if-changed={}", medui_path.display());
        fs::create_dir_all(&out_dir)?;

        // Both approved packages are always available from the facade; NumericDisplay budgets
        // resolve in the display package, everything else in the standard one (ADR-013).
        let standard_package = trustsc::default_standard_text_package()?;
        let display_packages = trustsc::default_display_text_packages()?;
        let display_refs = display_packages.iter().collect::<Vec<_>>();
        let image_packages = trustsc::default_image_packages()?;
        let compiled = trustsc_ui_dsl_authoring::compile_medui_file_to_rust_module(
            &medui_path,
            &generated_path,
            CompileOptions::new(width, height),
            TextPackages::with_displays(&standard_package, &display_refs),
            ImagePackages::new(&image_packages),
        )?;

        check_committed_package(&manifest_dir, &compiled)
    }
}

fn check_committed_package(
    manifest_dir: &Path,
    compiled: &CompiledScreenSpec,
) -> Result<(), DynError> {
    let root = workspace_root(manifest_dir);
    println!("cargo:rerun-if-changed={}", watched_path(root).display());
    let package = root
        .join("generated/screens")
        .join(&compiled.id)
        .join("package.json");
    match fs::read(&package) {
        Ok(committed) if committed == emit_screen_package_json(compiled).as_bytes() => Ok(()),
        Ok(_) => Err(format!(
            "{} differs from the compiled screen {}: run the baker (cargo run -p trustsc-screen-baker -- bake <recipe.toml> <package.json> <report.json>) and commit the result",
            package.display(),
            compiled.id
        )
        .into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", package.display()).into()),
    }
}

/// The nearest directory from `manifest_dir` upwards holding `Cargo.lock`, else `manifest_dir`.
fn workspace_root(manifest_dir: &Path) -> &Path {
    manifest_dir
        .ancestors()
        .find(|directory| directory.join("Cargo.lock").is_file())
        .unwrap_or(manifest_dir)
}

/// What Cargo has to watch so that a package created later is still checked: the screens
/// directory, else `generated/`. With neither, the absent screens directory, which makes Cargo
/// rerun the build script on every build; watching the root would scan `target/`.
fn watched_path(root: &Path) -> PathBuf {
    let screens = root.join("generated/screens");
    let generated = root.join("generated");
    if !screens.is_dir() && generated.is_dir() {
        generated
    } else {
        screens
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trustsc_ui_dsl_authoring::compile_medui_source;

    #[test]
    fn a_committed_package_that_differs_fails_the_build() {
        let standard = trustsc::default_standard_text_package().expect("text package");
        let source = "Screen Probe {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n    VulkanViewport {\n        id: view;\n        width: Fill;\n        height: 100px;\n        stream_source: \"SIM\";\n    }\n}\n";
        let compiled = compile_medui_source(
            source,
            &CompileOptions::new(800, 480),
            TextPackages::standard_only(&standard),
            ImagePackages::none(),
        )
        .expect("compiles");

        let root = env::temp_dir().join(format!("trustsc-build-{}", std::process::id()));
        let manifest_dir = root.join("app");
        let directory = root.join("generated/screens/Probe");
        fs::create_dir_all(&manifest_dir).expect("app dir");
        fs::create_dir_all(&directory).expect("package dir");
        fs::write(root.join("Cargo.lock"), "").expect("lock");

        check_committed_package(&manifest_dir, &compiled).expect("no committed package");
        fs::remove_dir_all(root.join("generated")).expect("remove");
        assert_eq!(watched_path(&root), root.join("generated/screens"));
        fs::create_dir_all(root.join("generated")).expect("generated dir");
        assert_eq!(watched_path(&root), root.join("generated"));
        fs::create_dir_all(&directory).expect("package dir");
        assert_eq!(watched_path(&root), root.join("generated/screens"));
        let package = directory.join("package.json");
        fs::write(&package, emit_screen_package_json(&compiled)).expect("write");
        check_committed_package(&manifest_dir, &compiled).expect("identical package");
        fs::write(&package, "{}\n").expect("write");
        let error = check_committed_package(&manifest_dir, &compiled).expect_err("stale");
        assert!(error.to_string().contains("run the baker"), "{error}");
        fs::remove_dir_all(&root).expect("cleanup");
    }
}
