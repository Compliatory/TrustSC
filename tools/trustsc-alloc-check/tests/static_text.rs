//! The static text path (ADR-024): no heap use, and the same output as the heap-backed path.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use trustsc::{TextPackage, TextRuntime};
use trustsc_core::Validates;
use trustsc_text_static::{StaticRun, StaticTemplate, StaticTextPackage, TextError};

include!(concat!(env!("OUT_DIR"), "/standard_text.rs"));
include!(concat!(env!("OUT_DIR"), "/display_text.rs"));

const CAPACITY: usize = 256;

thread_local! {
    // Per thread, so the test harness's own threads cannot disturb a measurement.
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAllocator;

// SAFETY: every method forwards its arguments unchanged to `System`; the only addition is a
// counter in const-initialized thread-local storage, which does not allocate.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(pointer, layout, new_size) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn count() {
    // `try_with`: an allocation during thread teardown must not panic inside the allocator.
    let _ = ALLOCATIONS.try_with(|counter| counter.set(counter.get() + 1));
}

fn allocations_during<T>(work: impl FnOnce() -> T) -> (usize, T) {
    let before = ALLOCATIONS.with(Cell::get);
    let value = work();
    (ALLOCATIONS.with(Cell::get) - before, value)
}

fn packages() -> [(&'static StaticTextPackage<'static>, TextPackage); 2] {
    [
        (&STANDARD_TEXT, trustsc::default_standard_text_package().expect("standard")),
        (&DISPLAY_TEXT, trustsc::default_display_text_package().expect("display")),
    ]
}

#[test]
fn validating_and_rendering_a_static_package_never_allocates() {
    let (allocations, ()) = allocations_during(|| {
        for package in [&STANDARD_TEXT, &DISPLAY_TEXT] {
            let validated = package.validate().expect("approved package");
            for run in package.runs {
                validated.measure_run_bounds(run.id).expect("bounds");
                validated.render_run::<CAPACITY>(run.id, 3, 5).expect("run");
            }
            for template in package.numeric_templates {
                validated
                    .render_numeric_template::<CAPACITY>(template.id, 7, 3, 5)
                    .expect("template");
            }
        }
        let standard = STANDARD_TEXT.validate().expect("approved package");
        standard
            .render_clock::<CAPACITY>(trustsc::DEFAULT_STANDARD_DIGITS_GLYPH_SET_ID, 23, 59, 59, 0, 0)
            .expect("clock");
        // Error paths allocate nothing either.
        assert_eq!(
            standard.render_run::<CAPACITY>("RUN-ABSENT", 0, 0),
            Err(TextError::UnknownRun)
        );
    });
    assert_eq!(allocations, 0);
}

#[test]
fn the_package_approval_check_never_allocates() {
    for (package, heap) in packages() {
        let digest = heap.verified_sha256().expect("committed digest");
        assert_eq!(package.content_sha256(), Some(digest));
        let approvals = [trustsc::PackageApproval {
            locale: "en-US",
            package_id: heap.package_id().expect("font").leak(),
            sha256: digest,
        }];
        let (allocations, outcome) = allocations_during(|| {
            (
                package.require_approval(&approvals, "en-US"),
                package.require_approval(&approvals, "fr-FR"),
            )
        });
        assert_eq!(outcome, (Ok(()), Err(TextError::PackageNotApproved)));
        assert_eq!(allocations, 0);
    }
}

#[test]
fn static_and_heap_paths_produce_the_same_commands() {
    for (fixed, heap) in packages() {
        let validated = fixed.validate().expect("approved package");
        let runtime = TextRuntime::<CAPACITY>::new(&heap).expect("approved package");
        assert_eq!(fixed.runs.len(), heap.runs.len());
        for run in &heap.runs {
            assert_eq!(
                validated.render_run::<CAPACITY>(&run.id, -4, 9).ok(),
                runtime.render_run(&run.id, -4, 9).ok()
            );
            assert_eq!(
                validated.measure_run_bounds(&run.id).ok(),
                heap.measure_run_bounds(run).ok()
            );
        }
        for template in &heap.numeric_templates {
            for value in [-5, 0, 7, 100, i64::MAX, i64::MIN] {
                assert_eq!(
                    validated.render_numeric_template::<CAPACITY>(&template.id, value, 1, 2).ok(),
                    runtime.render_numeric_template(&template.id, value, 1, 2).ok(),
                    "{} {value}",
                    template.id
                );
            }
        }
        for set in &heap.numeric_glyph_sets {
            let text: String = set.entries.iter().map(|entry| entry.character).collect();
            assert_eq!(
                validated.render_glyph_set_text::<CAPACITY>(&set.id, &text, 1, 2).ok(),
                runtime.render_glyph_set_text(&set.id, &text, 1, 2).ok()
            );
            assert_eq!(
                validated.render_clock::<CAPACITY>(&set.id, 12, 34, 56, 1, 2).ok(),
                runtime.render_clock(&set.id, 12, 34, 56, 1, 2).ok()
            );
            assert_eq!(
                validated.render_date::<CAPACITY>(&set.id, 2026, 12, 3, 1, 2).ok(),
                runtime.render_date(&set.id, 2026, 12, 3, 1, 2).ok()
            );
        }
    }
}

#[test]
fn both_validators_refuse_the_same_broken_packages() {
    let heap = trustsc::default_standard_text_package().expect("standard");
    let valid = STANDARD_TEXT;

    // A duplicated run id.
    let runs: Vec<StaticRun> = valid.runs.iter().chain(&valid.runs[..1]).copied().collect();
    let mut broken_heap = heap.clone();
    broken_heap.runs.push(heap.runs[0].clone());
    assert!(StaticTextPackage { runs: &runs, ..valid }.validate().is_err());
    assert!(broken_heap.validate().is_err());

    // A reference to a glyph the atlas no longer holds.
    let mut broken_heap = heap.clone();
    broken_heap.atlas_glyphs.clear();
    assert!(StaticTextPackage { atlas_glyphs: &[], ..valid }.validate().is_err());
    assert!(broken_heap.validate().is_err());

    // A malformed digest.
    let mut broken_heap = heap.clone();
    broken_heap.evidence.package_sha256 = "abc".to_string();
    assert!(StaticTextPackage { package_sha256: "abc", ..valid }.validate().is_err());
    assert!(broken_heap.validate().is_err());

    // Missing sections.
    assert!(StaticTextPackage { fonts: &[], ..valid }.validate().is_err());
    assert!(StaticTextPackage { atlases: &[], ..valid }.validate().is_err());
}

#[test]
fn both_validators_refuse_a_template_with_a_dangling_reference() {
    let heap = trustsc::default_display_text_package().expect("display");
    let valid = DISPLAY_TEXT;
    let first = valid.numeric_templates[0];
    type Break = (fn(&mut StaticTemplate<'static>), fn(&mut trustsc::NumericTemplate));
    let breaks: [Break; 3] = [
        (
            |fixed| fixed.glyph_set_id = "SET-ABSENT",
            |owned| owned.glyph_set_id = "SET-ABSENT".to_string(),
        ),
        (
            |fixed| fixed.prefix_run_id = Some("RUN-ABSENT"),
            |owned| owned.prefix_run_id = Some("RUN-ABSENT".to_string()),
        ),
        (
            |fixed| fixed.suffix_run_id = Some("RUN-ABSENT"),
            |owned| owned.suffix_run_id = Some("RUN-ABSENT".to_string()),
        ),
    ];

    for (break_fixed, break_owned) in breaks {
        let mut template = first;
        break_fixed(&mut template);
        let templates = [template];
        let broken = StaticTextPackage { numeric_templates: &templates, ..valid };
        assert!(broken.validate().is_err());

        let mut broken = heap.clone();
        break_owned(&mut broken.numeric_templates[0]);
        assert!(broken.validate().is_err());
    }
}

#[test]
fn origins_at_the_edge_of_the_coordinate_range_fail_instead_of_wrapping() {
    let validated = STANDARD_TEXT.validate().expect("approved package");
    let run = STANDARD_TEXT.runs[0].id;
    let digits = trustsc::DEFAULT_STANDARD_DIGITS_GLYPH_SET_ID;
    assert_eq!(
        validated.render_run::<CAPACITY>(run, i32::MAX, 0),
        Err(TextError::CoordinateOverflow)
    );
    assert_eq!(
        validated.render_clock::<CAPACITY>(digits, 1, 2, 3, i32::MAX, 0),
        Err(TextError::CoordinateOverflow)
    );
    let bounds = validated.measure_run_bounds(run).expect("bounds");
    assert_eq!(
        trustsc_text_static::layout::place_in((i32::MAX, 0, u32::MAX, 10), bounds, true),
        Err(TextError::CoordinateOverflow)
    );
}

#[test]
fn both_validators_refuse_a_malformed_locale() {
    let heap = trustsc::default_standard_text_package().expect("standard");
    let valid = STANDARD_TEXT;

    let mut runs = valid.runs.to_vec();
    runs[0].locale = "en_US";
    let mut broken_heap = heap.clone();
    broken_heap.runs[0].locale = "en_US".to_string();

    assert_eq!(
        StaticTextPackage { runs: &runs, ..valid }.validate().err(),
        Some(TextError::MalformedLocaleTag)
    );
    assert_eq!(
        broken_heap.validate().expect_err("malformed locale").code(),
        Some(trustsc::MALFORMED_LOCALE_TAG)
    );
}
