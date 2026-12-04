fn main() -> Result<(), Box<dyn std::error::Error>> {
    trustsc_build::MeduiScreen::new("neurosense.medui")
        .surface(1920, 1080)
        .compile()?;
    // Phase 1 (Hugging Face-style demonstrator) points this at generated/models/eeg-demo/package.json;
    // Phase 2 (production) repoints it at a manufacturer's own clinically-qualified weights baked
    // by the same tools/trustsc-ml-baker pipeline; the application then approves it by its digest
    // (APPROVED_MODEL in src/app_logic.rs, ADR-017).
    trustsc_build::ModelPackage::new("../../generated/models/eeg-demo/package.json").compile()?;
    trustsc_build::ScenarioSet::new("verify/scenarios").compile()
}
