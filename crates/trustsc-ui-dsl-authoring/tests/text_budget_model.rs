//! The compiler's text budget against the contract's arithmetic (MEDUI-DEC-012, #247), on the
//! committed standard text package.

use trustsc::default_standard_text_package;
use trustsc_ui_dsl_authoring::{
    CompileOptions, ImagePackages, LineMetrics, TextPackages, compile_medui_source_to_rust,
};

/// A run measures as the contract's box: `(lines - 1) * lineAdvance + lineHeight`.
#[test]
fn every_committed_run_measures_as_the_contract_box() {
    let package = default_standard_text_package().expect("the standard package loads");
    let mut multi_line = 0;
    for string in &package.approved_strings {
        let run = package
            .find_run_for_string(&string.id, &string.locale)
            .expect("a run");
        let measure = package.measure_run(run).expect("measures");
        let metrics = LineMetrics {
            advance: measure.line_advance,
            height: measure.line_height,
        };
        assert_eq!(
            u64::from(measure.height),
            metrics.required_height(measure.lines),
            "{} in {}",
            string.id,
            string.locale
        );
        multi_line += usize::from(measure.lines > 1);
    }
    assert!(multi_line > 0, "the package has no wrapped run to compare");
}

/// The contract takes the worst case of the lines over the locales and of the line height over the
/// locales, not each locale's own height: `STR-HELLO-NOTICE` breaks into 3 lines in fr-FR and ru-RU
/// and has its tallest line in vi-VN, so the box needs 2 * 20 + 18 = 58 px although no one locale
/// is taller than 57.
#[test]
fn the_height_is_the_worst_lines_with_the_worst_line_height() {
    let package = default_standard_text_package().expect("the standard package loads");
    let compile = |height: u32| {
        let source = format!(
            "Screen Probe {{\n    layout: Vertical {{ spacing: 0px; padding: 0px; }}\n    Label {{\n        id: notice;\n        width: Fill;\n        height: {height}px;\n        text: t(\"STR-HELLO-NOTICE\");\n        color: Theme.Colors.Title;\n    }}\n}}\n"
        );
        compile_medui_source_to_rust(
            &source,
            CompileOptions::new(800, 480),
            TextPackages::standard_only(&package),
            ImagePackages::none(),
        )
    };
    let error = compile(57).expect_err("57 px holds no worst case");
    assert_eq!(error.code(), Some("MEDUI-E050"));
    assert!(error.to_string().contains("height=58 (lines=3)"), "{error}");
    compile(58).expect("58 px holds the worst case");
}

/// A key with no supplied measurement is an error, not an unchecked pass.
#[test]
fn a_key_without_a_measurement_is_not_judged_as_fitting() {
    use trustsc_ui_dsl_authoring::{
        KeyMeasurement, SuppliedText, check_supplied_text_budget, parse_medui_source,
        resolve_layout,
    };
    let source = "Screen Probe {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n    surface: 200px, 100px;\n    Label {\n        id: notice;\n        width: 120px;\n        height: 36px;\n        text: t(\"STR-NOTICE\");\n        color: Theme.Colors.Title;\n    }\n}\n";
    let screen = parse_medui_source(source).expect("parses");
    let compiled = resolve_layout(&screen, None).screen.expect("lays out");
    let metrics = LineMetrics {
        advance: 20,
        height: 16,
    };
    let none = SuppliedText {
        locales: vec!["en-US".into()],
        line_metrics: metrics,
        measurements: Vec::new(),
    };
    assert!(check_supplied_text_budget(&screen, &compiled, &none).is_err());
    let other = SuppliedText {
        locales: vec!["en-US".into()],
        line_metrics: metrics,
        measurements: vec![KeyMeasurement {
            locale: "en-US".into(),
            key: "STR-OTHER".into(),
            width: 1,
            lines: 1,
        }],
    };
    assert!(check_supplied_text_budget(&screen, &compiled, &other).is_err());
    let own = SuppliedText {
        locales: vec!["en-US".into()],
        line_metrics: metrics,
        measurements: vec![KeyMeasurement {
            locale: "en-US".into(),
            key: "STR-NOTICE".into(),
            width: 100,
            lines: 2,
        }],
    };
    assert_eq!(
        check_supplied_text_budget(&screen, &compiled, &own),
        Ok(Vec::new())
    );
}

/// A measurement in a locale that is not approved does not enter the worst case.
#[test]
fn an_unapproved_locale_does_not_set_the_worst_case() {
    use trustsc_ui_dsl_authoring::{
        KeyMeasurement, SuppliedText, check_supplied_text_budget, parse_medui_source,
        resolve_layout,
    };
    let source = "Screen Probe {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n    surface: 200px, 100px;\n    Label {\n        id: notice;\n        width: 120px;\n        height: 36px;\n        text: t(\"STR-NOTICE\");\n        color: Theme.Colors.Title;\n    }\n}\n";
    let screen = parse_medui_source(source).expect("parses");
    let compiled = resolve_layout(&screen, None).screen.expect("lays out");
    let measure = |locale: &str, width| KeyMeasurement {
        locale: locale.into(),
        key: "STR-NOTICE".into(),
        width,
        lines: 1,
    };
    let supplied = SuppliedText {
        locales: vec!["en-US".into()],
        line_metrics: LineMetrics {
            advance: 20,
            height: 16,
        },
        measurements: vec![measure("en-US", 100), measure("de-DE", 500)],
    };
    assert_eq!(
        check_supplied_text_budget(&screen, &compiled, &supplied),
        Ok(Vec::new())
    );
}
