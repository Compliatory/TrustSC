//! TrustSC's equivalent of MduX's `EndoscopeMonitor` screen, kept so the two projects' evidence
//! can be compared (#183, docs/parity/evidence-comparison.md). A comparison fixture: nothing is
//! fed and no control does anything. Its `--verify-ui` run fails (the document records why), so
//! it has no committed screen package or verification file.

trustsc::include_medui_screen!();

use trustsc::{
    AppDirective, ComplianceProgram, DeviceContext, FrameworkBuilder, Requirement, RequirementId,
    SafetyClass, UiSdkConfig, VerificationCase, VerificationMethod,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let device = DeviceContext::new(
        "Acme Medical",
        "TrustSC Endoscope Monitor Comparison",
        "endoscope-monitor-ui",
        "0.1.0",
        SafetyClass::B,
    )?;

    let mut compliance = ComplianceProgram::new(device.clone());
    for (requirement, verification, title) in [
        ("REQ-EM-001", "VER-EM-001", "Show the insufflation pressure"),
        ("REQ-EM-002", "VER-EM-002", "Show the classifier state"),
        ("REQ-EM-003", "VER-EM-003", "Offer the emergency halt control"),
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
        .with_ui(UiSdkConfig::vulkan_class_b(1280, 720, 16))
        .with_screen(screen)
        .build()?;

    trustsc_vulkan_winit::App::new(framework, screen)
        .with_screen_digest(medui_screen::GENERATED_MEDUI_SCREEN_DIGEST)
        // The screen declares `TriggerHalt`, which `App::run` refuses without an input closure.
        .with_input(|_, _| AppDirective::Continue)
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
