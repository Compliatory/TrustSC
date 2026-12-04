// Test support, `include!`d by the tests that bind a hand-written screen: approves the screen for
// the committed packages, as the MedUI compiler would have.
#[allow(dead_code)]
fn approved(screen: &trustsc::CompiledScreenPackage) -> &'static trustsc::CompiledScreenPackage {
    fn text(locale: &'static str, package: &trustsc::TextPackage) -> trustsc::PackageApproval {
        trustsc::PackageApproval {
            locale,
            package_id: package.package_id().expect("font").leak(),
            sha256: package.verified_sha256().expect("committed digest"),
        }
    }
    let standard = trustsc::default_standard_text_package().expect("standard package");
    let displays = trustsc::default_display_text_packages().expect("display packages");
    let images = trustsc::default_image_packages().expect("image packages");
    Box::leak(Box::new(trustsc::CompiledScreenPackage {
        approved_text_packages: vec![text("en-US", &standard), text("fr-FR", &standard)].leak(),
        approved_font_packages: displays.iter().map(|p| text("", p)).collect::<Vec<_>>().leak(),
        approved_image_packages: images
            .iter()
            .map(|image| trustsc::PackageApproval {
                locale: "",
                package_id: image.id.clone().leak(),
                sha256: image.verified_sha256().expect("committed digest"),
            })
            .collect::<Vec<_>>()
            .leak(),
        ..*screen
    }))
}
