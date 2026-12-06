//! TrustSC's build of the common MduX/TrustSC reference screen
//! (docs/parity/reference-screen/README.md). A comparison fixture: nothing is fed and no control
//! does anything. Its screen package and verification file are committed and checked in CI.
//!
//! `--input-probe=X,Y[;X,Y...]` prints the control each authored point resolves to and the keyboard
//! focus order, then exits: no window, no device. The interoperability comparison
//! (`scripts/interop/run.py`) feeds it the pixels MduX's scenario compiler resolves.

trustsc::include_medui_screen!();

use trustsc::{
    ComplianceProgram, DeviceContext, FrameworkBuilder, Requirement, RequirementId, SafetyClass,
    UiSdkConfig, VerificationCase, VerificationMethod,
};

/// One line per point (`press X Y button|critical|text-input|none|refused <id or error>`), then the
/// focus order.
fn input_probe(points: &str) -> Result<(), Box<dyn std::error::Error>> {
    use trustsc::PressTarget;

    let screen = medui_screen::screen();
    for point in points.split(';') {
        let (x, y) = point.split_once(',').ok_or("a point is X,Y")?;
        let (x, y): (i32, i32) = (x.trim().parse()?, y.trim().parse()?);
        let described = match trustsc::resolve_press(screen, x, y) {
            Ok(None) => "none".to_string(),
            Ok(Some(PressTarget::Button { node_id, .. })) => format!("button {node_id}"),
            Ok(Some(PressTarget::Critical { node_id, .. })) => format!("critical {node_id}"),
            Ok(Some(PressTarget::TextInput { node_id })) => format!("text-input {node_id}"),
            Err(error) => format!("refused {error}"),
        };
        println!("press {x} {y} {described}");
    }
    let order: Vec<&str> = trustsc::InputResolver::new(screen).focus_order().collect();
    println!("focus-order {}", order.join(" "));
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(points) =
        std::env::args().find_map(|a| a.strip_prefix("--input-probe=").map(str::to_owned))
    {
        return input_probe(&points);
    }
    let device = DeviceContext::new(
        "Acme Medical",
        "TrustSC Common Reference Screen",
        "reference-screen-ui",
        "0.1.0",
        SafetyClass::B,
    )?;

    let mut compliance = ComplianceProgram::new(device.clone());
    for (requirement, verification, title) in [
        ("REQ-REF-001", "VER-REF-001", "Show the monitor status"),
        ("REQ-REF-002", "VER-REF-002", "Show the index value"),
        (
            "REQ-REF-003",
            "VER-REF-003",
            "Accept the patient identifier",
        ),
        (
            "REQ-REF-004",
            "VER-REF-004",
            "Offer the acknowledge control",
        ),
        ("REQ-REF-005", "VER-REF-005", "Offer the fault control"),
    ] {
        let requirement_id = RequirementId::new(requirement)?;
        compliance.add_requirement(Requirement::new(
            requirement_id.clone(),
            title,
            "IEC62304-5.2",
            "Verify the rendered screen against the compiled screen",
        )?);
        compliance.add_verification(VerificationCase::new(
            verification,
            requirement_id,
            VerificationMethod::Test,
            "Render the screen offscreen and run the automated checks",
        )?);
    }

    let screen = medui_screen::screen();
    let framework = FrameworkBuilder::new()
        .with_device(device)
        .with_compliance(compliance)
        .with_ui(UiSdkConfig::vulkan_class_b(960, 540, 16))
        .with_screen(screen)
        .build()?;

    trustsc_vulkan_winit::App::new(framework, screen)
        .with_screen_digest(medui_screen::GENERATED_MEDUI_SCREEN_DIGEST)
        .with_verification_file(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../generated/screens/ReferenceScreen/verification.json"
        ))
        .run_from_env()
}

#[cfg(test)]
mod tests {
    include!("../../../crates/trustsc/test-support/press_agreement.rs");

    #[test]
    fn every_control_of_the_screen_is_reached_and_unobscured() {
        assert_presses_agree_with_paint(super::medui_screen::screen());
    }
}
