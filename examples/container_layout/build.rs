fn main() -> Result<(), Box<dyn std::error::Error>> {
    trustsc_build::MeduiScreen::new("container_layout.medui")
        .surface(528, 400)
        .compile()
}
