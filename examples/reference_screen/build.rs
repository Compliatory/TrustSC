fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The source is the one proposed to MedUI, compiled in place: there is no second copy.
    trustsc_build::MeduiScreen::new("../../docs/parity/reference-screen/ReferenceScreen.medui")
        .surface(960, 540)
        .compile()
}
