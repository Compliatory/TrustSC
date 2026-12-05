//! The static model path (ADR-017, ADR-024): no heap use, and bit-identical outputs to the
//! heap-backed path for the committed `generated/models/eeg-demo/` package.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use trustsc::{
    MODEL_DIGEST_MISMATCH, MODEL_NOT_APPROVED, MlLayer, MlTensor, ModelApproval, ModelPackage,
};
use trustsc_core::Validates;
use trustsc_ml_runtime::Classifier1D;
use trustsc_ml_static::{
    ModelError, StaticClassifier1D, StaticGoldenVector, StaticLayer, StaticModelPackage,
    StaticTensor,
};

mod heap {
    include!(concat!(env!("OUT_DIR"), "/trustsc_ml_model.rs"));
}
include!(concat!(env!("OUT_DIR"), "/trustsc_ml_model_static.rs"));

const UNITS: usize = 64;
const CLASSES: usize = 3;
/// What an application would write for the committed package.
const APPROVED: ModelApproval =
    ModelApproval::from_hex("12327a26e41c8459435d30680b48bc6fcdc8150a419d22f3ed3b86dfe873cc50")
        .expect("64 lowercase hexadecimal digits");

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

fn bits<'a>(values: impl IntoIterator<Item = &'a f32>) -> Vec<u32> {
    values.into_iter().map(|value| value.to_bits()).collect()
}

/// Golden inputs, then inputs the package was not baked with.
fn inputs() -> Vec<Vec<f32>> {
    let mut inputs: Vec<Vec<f32>> = MODEL.golden_vectors.iter().map(|v| v.input.to_vec()).collect();
    for seed in 1..=8u32 {
        inputs.push((0..UNITS as u32).map(|i| ((i * seed) % 17) as f32 * 0.07).collect());
    }
    inputs
}

#[test]
fn validating_and_predicting_on_the_static_path_never_allocates() {
    let (allocations, ()) = allocations_during(|| {
        let validated = MODEL.validate().expect("committed package");
        let classifier = StaticClassifier1D::<UNITS, CLASSES>::new(validated, APPROVED, f32::exp)
            .expect("golden self-test");
        for vector in MODEL.golden_vectors {
            classifier.predict(vector.input).expect("prediction");
        }
        // Error paths allocate nothing either.
        assert_eq!(
            classifier.predict(&[0.0]),
            Err(ModelError::InputLength { expected: UNITS, actual: 1 })
        );
        assert_eq!(
            StaticClassifier1D::<2, CLASSES>::new(validated, APPROVED, f32::exp).err(),
            Some(ModelError::CapacityExceeded { units: UNITS, max_units: 2 })
        );
        assert_eq!(
            StaticClassifier1D::<UNITS, 1>::new(validated, APPROVED, f32::exp).err(),
            Some(ModelError::TooManyClasses { classes: CLASSES, max_out: 1 })
        );
    });
    assert_eq!(allocations, 0);
}

#[test]
fn both_paths_produce_bit_identical_outputs() {
    let package = heap::model();
    let heap = Classifier1D::<UNITS, CLASSES>::new(&package, APPROVED).expect("heap self-test");
    let fixed = StaticClassifier1D::<UNITS, CLASSES>::new(MODEL.validate().unwrap(), APPROVED, f32::exp)
        .expect("static self-test");

    assert_eq!(MODEL.golden_vectors.len(), package.golden_vectors.len());
    for (expected, vector) in package.golden_vectors.iter().zip(MODEL.golden_vectors) {
        assert_eq!(bits(vector.input), bits(&expected.input));
        assert_eq!(bits(vector.expected), bits(&expected.expected));
        let output = fixed.predict(vector.input).unwrap();
        assert_eq!(bits(output.scores()), bits(&expected.expected));
    }
    for tensor in &package.tensors {
        assert_eq!(bits(MODEL.find_tensor(&tensor.id).unwrap().data), bits(&tensor.data));
    }
    for input in inputs() {
        let from_heap = heap.predict(&input).unwrap();
        let from_static = fixed.predict(&input).unwrap();
        assert_eq!(from_static.class, from_heap.class);
        assert_eq!(bits(from_static.scores()), bits(from_heap.scores()));
    }
}

/// Every single-bit flip of every weight and bias, on both paths. The static refusals are counted
/// too: a refused package allocates nothing either.
#[test]
fn every_flipped_weight_bit_is_refused_on_both_paths() {
    let mut package = heap::model();
    let mut flips = 0;
    for (index, tensor) in MODEL.tensors.iter().enumerate() {
        let mut data = tensor.data.to_vec();
        for element in 0..data.len() {
            for bit in 0..32 {
                let mask = 1u32 << bit;
                let original = data[element];
                data[element] = f32::from_bits(original.to_bits() ^ mask);
                package.tensors[index].data[element] = data[element];

                let error = Classifier1D::<UNITS, CLASSES>::new(&package, APPROVED).expect_err("heap");
                assert_eq!(error.code(), Some(MODEL_DIGEST_MISMATCH), "{error}");

                let mut tensors = MODEL.tensors.to_vec();
                tensors[index] = StaticTensor { data: &data, ..*tensor };
                let swapped = StaticModelPackage {
                    tensors: &tensors,
                    ..MODEL
                };
                let (allocations, refusal) = allocations_during(|| {
                    let validated = swapped.validate().expect("still structurally valid");
                    StaticClassifier1D::<UNITS, CLASSES>::new(validated, APPROVED, f32::exp).err()
                });
                assert_eq!(refusal, Some(ModelError::DigestMismatch));
                assert_eq!(allocations, 0);

                data[element] = original;
                package.tensors[index].data[element] = original;
                flips += 1;
            }
        }
    }
    let parameters: usize = MODEL.tensors.iter().map(|tensor| tensor.data.len()).sum();
    assert_eq!(flips, parameters * 32);
    assert_eq!(flips, 6240);
}

#[test]
fn the_heap_and_static_forms_record_and_have_the_same_digest() {
    let package = heap::model();
    assert_eq!(package.content_sha256(), MODEL.content_sha256());
    package.verify_content().expect("committed package");
    assert!(trustsc_ml_static::digest_matches(
        &MODEL.content_sha256(),
        MODEL.evidence.package_sha256
    ));
}

/// A package whose evidence was recomputed after a weight changed agrees with itself. The
/// approval refuses it; and the golden self-test stays behind the approval: even approved, it is
/// refused when a golden output changes.
#[test]
fn a_resealed_weight_change_is_not_approved_and_still_fails_the_self_test() {
    const TENSOR: &str = "dense1.weight";
    const BIT: u32 = 1 << 30;

    let mut package = heap::model();
    let tensor = package.tensors.iter_mut().find(|t| t.id == TENSOR).unwrap();
    tensor.data[0] = f32::from_bits(tensor.data[0].to_bits() ^ BIT);
    let hex: String = package
        .content_sha256()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    package.evidence.package_sha256 = hex.clone();
    package.verify_content().expect("self-consistent");
    let error = Classifier1D::<UNITS, CLASSES>::new(&package, APPROVED).expect_err("not approved");
    assert_eq!(error.code(), Some(MODEL_NOT_APPROVED), "{error}");
    let resealed = ModelApproval { sha256: package.content_sha256() };
    let error = Classifier1D::<UNITS, CLASSES>::new(&package, resealed).expect_err("heap self-test");
    assert!(error.to_string().contains("fail-closed"), "{error}");

    let mut data = MODEL.find_tensor(TENSOR).unwrap().data.to_vec();
    data[0] = f32::from_bits(data[0].to_bits() ^ BIT);
    let tensors: Vec<StaticTensor<'_>> = MODEL
        .tensors
        .iter()
        .map(|t| StaticTensor {
            data: if t.id == TENSOR { &data } else { t.data },
            ..*t
        })
        .collect();
    let mut evidence = MODEL.evidence;
    evidence.package_sha256 = &hex;
    let swapped = StaticModelPackage {
        tensors: &tensors,
        evidence,
        ..MODEL
    };
    let validated = swapped.validate().expect("still structurally valid");
    let (allocations, refusal) = allocations_during(|| {
        StaticClassifier1D::<UNITS, CLASSES>::new(validated, APPROVED, f32::exp).err()
    });
    assert_eq!(refusal, Some(ModelError::NotApproved));
    assert_eq!(allocations, 0);
    assert!(matches!(
        StaticClassifier1D::<UNITS, CLASSES>::new(validated, resealed, f32::exp),
        Err(ModelError::SelfTestFailed { .. })
    ));
}

/// A sample of broken packages, not a proof that the two rule sets are equivalent.
#[test]
fn both_validators_refuse_the_same_broken_packages() {
    let refused = |heap_edit: fn(&mut ModelPackage), static_package: StaticModelPackage<'_>| {
        let mut package = heap::model();
        heap_edit(&mut package);
        assert!(package.validate().is_err(), "heap accepted");
        assert!(static_package.validate().is_err(), "static accepted");
    };

    refused(|p| p.model_id = " ".into(), StaticModelPackage { model_id: " ", ..MODEL });
    refused(|p| p.input_spec.length = 0, StaticModelPackage { input_length: 0, ..MODEL });
    refused(|p| p.input_spec.length = 63, StaticModelPackage { input_length: 63, ..MODEL });
    refused(|p| p.output_spec.classes = 2, StaticModelPackage { classes: 2, ..MODEL });
    refused(
        |p| p.output_spec.labels[1] = p.output_spec.labels[0].clone(),
        StaticModelPackage {
            labels: &["AWAKE", "AWAKE", "BURST_SUPPRESSION"],
            ..MODEL
        },
    );
    refused(|p| p.layers.clear(), StaticModelPackage { layers: &[], ..MODEL });
    refused(
        |p| p.layers.insert(0, MlLayer::MaxPool1D { window: 0, stride: 1 }),
        StaticModelPackage {
            layers: &[StaticLayer::MaxPool1D { window: 0, stride: 1 }, StaticLayer::Flatten],
            ..MODEL
        },
    );
    refused(|p| p.tensors.clear(), StaticModelPackage { tensors: &[], ..MODEL });
    refused(
        |p| {
            let copy: MlTensor = p.tensors[0].clone();
            p.tensors.push(copy);
        },
        StaticModelPackage {
            tensors: &[MODEL.tensors[0], MODEL.tensors[1], MODEL.tensors[0]],
            ..MODEL
        },
    );
    refused(
        |p| p.tensors[0].data.truncate(1),
        StaticModelPackage {
            tensors: &[
                StaticTensor { data: &[0.0], ..MODEL.tensors[0] },
                MODEL.tensors[1],
            ],
            ..MODEL
        },
    );
    refused(
        |p| p.golden_vectors.clear(),
        StaticModelPackage { golden_vectors: &[], ..MODEL },
    );
    refused(
        |p| p.golden_vectors[0].expected.truncate(1),
        StaticModelPackage {
            golden_vectors: &[StaticGoldenVector { input: &[0.0; UNITS], expected: &[0.0] }],
            ..MODEL
        },
    );
    let mut evidence = MODEL.evidence;
    evidence.package_sha256 = "ABC";
    refused(
        |p| p.evidence.package_sha256 = "ABC".into(),
        StaticModelPackage { evidence, ..MODEL },
    );
}
