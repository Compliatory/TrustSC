//! The nested-container fixture screen (ADR-029): a `Column` holding a `Grid` of images and an
//! `Overlay` badge, rendered and verified in CI.

trustsc::include_medui_screen!();

use trustsc::{
    ComplianceProgram, DeviceContext, FrameworkBuilder, Requirement, RequirementId, SafetyClass,
    UiComponent, UiSdkConfig, VerificationCase, VerificationMethod,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let device = DeviceContext::new(
        "Acme Medical",
        "TrustSC Container Layout",
        "container-layout-ui",
        "0.1.0",
        SafetyClass::B,
    )?;
    let requirement_id = RequirementId::new("REQ-LAYOUT-001")?;

    let mut compliance = ComplianceProgram::new(device.clone());
    compliance.add_requirement(Requirement::new(
        requirement_id.clone(),
        "Render the nested-container fixture screen",
        "IEC62304-5.2",
        "Verify the rendered rectangles against the compiled screen",
    )?);
    compliance.add_verification(VerificationCase::new(
        "VER-LAYOUT-001",
        requirement_id.clone(),
        VerificationMethod::Test,
        "Compare an offscreen render of the screen pixel by pixel",
    )?);

    let screen = medui_screen::screen();
    let framework = FrameworkBuilder::new()
        .with_device(device)
        .with_compliance(compliance)
        .with_ui(UiSdkConfig::vulkan_class_b(528, 400, 16))
        .with_screen(screen)
        // No node draws text or names a requirement, so none is derived from the screen.
        .add_component(UiComponent::new("badge-mark", "badge-mark", vec![requirement_id])?)
        .build()?;

    trustsc_vulkan_winit::App::new(framework, screen)
        .with_screen_digest(medui_screen::GENERATED_MEDUI_SCREEN_DIGEST)
        .with_verification_file(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../generated/screens/ContainerLayout/verification.json"
        ))
        .run_from_env()
}

#[cfg(test)]
mod pixel_tests;

#[cfg(test)]
mod tests {
    include!("../../../crates/trustsc/test-support/press_agreement.rs");

    #[test]
    fn every_control_of_the_screen_is_reached_and_unobscured() {
        assert_presses_agree_with_paint(super::medui_screen::screen());
    }
}
