//! Generates the static form of the approved packages and of the eeg-demo model the tests
//! compare with the heap forms, and the Class C monitor screen and scenarios they replay.

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").ok_or("OUT_DIR is not set")?);
    trustsc_build::emit_static_text_package(
        &trustsc::default_standard_text_package()?,
        "standard_text",
        &out_dir,
    )?;
    trustsc_build::emit_static_text_package(
        &trustsc::default_display_text_package()?,
        "display_text",
        &out_dir,
    )?;
    let model = "../../generated/models/eeg-demo/package.json";
    trustsc_build::ModelPackage::new(model).compile()?;
    trustsc_build::ModelPackage::new(model).emit_static()?;
    // The Class C monitor's screen and scenarios, for the scenario replay check.
    trustsc_build::MeduiScreen::new("../../examples/class_c_monitor/neurosense.medui")
        .surface(1920, 1080)
        .compile()?;
    trustsc_build::ScenarioSet::new("../../examples/class_c_monitor/verify/scenarios").compile()?;
    Ok(())
}
