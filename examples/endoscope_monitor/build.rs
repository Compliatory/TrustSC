fn main() -> Result<(), Box<dyn std::error::Error>> {
    trustsc_build::MeduiScreen::new("endoscope_monitor.medui")
        .surface(1280, 720)
        .compile()
}
