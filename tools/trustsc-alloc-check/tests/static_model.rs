//! The static model path (ADR-017, ADR-024): no heap use, and bit-identical outputs to the
//! heap-backed path for the committed `generated/models/eeg-demo/` package.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use trustsc::{MlLayer, MlTensor, ModelPackage};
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
        let classifier = StaticClassifier1D::<UNITS, CLASSES>::new(validated, f32::exp)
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
            StaticClassifier1D::<2, CLASSES>::new(validated, f32::exp).err(),
            Some(ModelError::CapacityExceeded { units: UNITS, max_units: 2 })
        );
        assert_eq!(
            StaticClassifier1D::<UNITS, 1>::new(validated, f32::exp).err(),
            Some(ModelError::TooManyClasses { classes: CLASSES, max_out: 1 })
        );
    });
    assert_eq!(allocations, 0);
}

#[test]
fn both_paths_produce_bit_identical_outputs() {
    let package = heap::model();
    let heap = Classifier1D::<UNITS, CLASSES>::new(&package).expect("heap self-test");
    let fixed = StaticClassifier1D::<UNITS, CLASSES>::new(MODEL.validate().unwrap(), f32::exp)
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

/// Flips one exponent bit of one weight. Not every single-bit flip changes an output (a low
/// mantissa bit can round away), so the self-test is not an integrity check of the weights.
#[test]
fn one_flipped_weight_bit_fails_the_self_test_on_both_paths() {
    const TENSOR: &str = "dense1.weight";
    const BIT: u32 = 1 << 30;

    let mut package = heap::model();
    let tensor = package.tensors.iter_mut().find(|t| t.id == TENSOR).unwrap();
    tensor.data[0] = f32::from_bits(tensor.data[0].to_bits() ^ BIT);
    package.validate().expect("still structurally valid");
    let error = Classifier1D::<UNITS, CLASSES>::new(&package).expect_err("heap self-test");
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
    let swapped = StaticModelPackage {
        tensors: &tensors,
        ..MODEL
    };
    let validated = swapped.validate().expect("still structurally valid");
    assert!(matches!(
        StaticClassifier1D::<UNITS, CLASSES>::new(validated, f32::exp),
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
