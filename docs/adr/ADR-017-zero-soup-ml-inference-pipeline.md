# ADR-017: Zero-SOUP machine-learning inference pipeline

## Status

Accepted

## Context

Manufacturers building on TrustSC want to embed learned models — starting with signal-classification
use cases such as classifying an EEG spectral stream into depth-of-anesthesia states, the domain of the
NeuroSense 500 example (`examples/class_c_monitor`) — without pulling ONNX Runtime, PyTorch, or any
other large, unaudited native inference stack into a Class B/C device. At the same time, teams need a
low-cost way to prototype with openly available pretrained weights (e.g. downloaded from Hugging Face)
before an organization has its own qualified training data, and then to move to production **without
rewriting or re-validating the inference engine** — only the weights change.

This is the same shape of problem ADR-001 already solved for text: keep high-variability,
allocation-heavy authoring logic (Unicode shaping, font rasterization) out of the safety-critical
runtime, and let the runtime consume only an immutable, pre-validated artifact. ADR-005 and ADR-012
establish the governed/adapter/tools trust-zone split and the "host-only tool bakes committed,
byte-verified evidence" pattern (`tools/trustsc-font-baker` → `generated/fonts/...`). This ADR applies both
to machine-learning inference.

## Decision

1. **Split the ML subsystem into three governed crates, mirroring the text pipeline (ADR-001):**
   - `trustsc-ml-schema` — the shared contract: `ModelPackage`, layer/tensor types, golden self-test
     vectors, and a `DeterminismEvidence` fingerprint. No I/O, no parsing logic. Depends only on
     `trustsc-core`.
   - `trustsc-ml-authoring` — host-side: imports weights (safetensors, hand-parsed — see point 6),
     validates the declared architecture, deterministically compiles a `ModelPackage`, and generates
     golden input/output vectors by running the package through the same kernels the runtime uses.
   - `trustsc-ml-runtime` — device-side: an immutable-package inference engine (`Classifier1D`) doing only
     Dense, Conv1D, pooling, and elementwise-activation arithmetic in safe, `#![forbid(unsafe_code)]`
     Rust. No file I/O, no dynamic graph construction, no heap allocation in `predict`.
2. **Weights are data, not code.** A `ModelPackage` is authored once, offline, by
   `tools/trustsc-ml-baker` (mirroring `tools/trustsc-font-baker`) and committed as evidence under
   `generated/models/<id>/{package.json,report.json}` — e.g. `generated/models/eeg-demo/` for the
   NeuroSense 500 demonstrator — byte-verified by CI exactly like font and shader evidence. The
   device-side application embeds the package via generated Rust source
   (`trustsc_build::ModelPackage` + `trustsc::include_model!()`), the same JSON-to-Rust codegen path already
   used for text and image packages. **Swapping a manufacturer's own clinically-qualified weights for
   the Hugging Face demonstrator weights means re-running the baker against a different recipe and
   regenerating `package.json` — zero change to `trustsc-ml-runtime` or to application source.** This is
   the two-phase workflow: Phase 1 (demonstrator) imports open weights; Phase 2 (production) imports the
   manufacturer's own trained, clinically-validated, or synthetically-generated weights through the
   identical pipeline.
3. **Determinism is enforced by strictly-ordered scalar arithmetic, not merely by pinning inputs.**
   Every kernel in `trustsc-ml-runtime` accumulates in a single, fixed, documented order (e.g. Conv1D sums
   over input channel then kernel tap; Dense sums over input feature) using plain `f32` multiply-then-add
   — never `f32::mul_add`/FMA and never SIMD intrinsics, both of which can produce different rounding
   than the equivalent scalar sequence. This is what lets `trustsc-ml-authoring` compute "golden" reference
   outputs on the host and have `trustsc-ml-runtime` reproduce them bit-for-bit on the device.
4. **Golden vectors are baked into the package and self-tested at runtime construction.**
   `ModelPackage.golden_vectors` holds host-computed input→output pairs. `Classifier1D::new()` re-runs
   every golden vector and fails closed (returns an error, refuses to construct) if any output diverges
   from the recorded expectation. This is a genuine Class C safety control: it detects toolchain
   miscompilation, target floating-point drift, or a corrupted/mismatched package before the device ever
   classifies a real signal — the ML analogue of `TextRuntime::new()` validating a text package once at
   startup (ADR-003).
5. **v1 scope is `f32` tensors and a small kernel set: `Dense`, `Conv1D`, `MaxPool1D`/`AvgPool1D`,
   `Flatten`, and the `Relu`/`Sigmoid`/`Softmax` activations** — sufficient for lightweight MLP and 1D-CNN
   signal classifiers. Quantized (`int8`) inference is out of scope for v1 and is deferred to a future
   ADR; `trustsc-ml-schema` rejects any package declaring a dtype other than `F32`.
6. **Weight import avoids adding runtime-adjacent SOUP.** The safetensors format is a `u64` header
   length, a JSON header describing each tensor's name/dtype/byte-range, and raw tensor bytes.
   `trustsc-ml-authoring` hand-parses this directly using the already-registered `serde_json`, rather than
   pulling in a dedicated `safetensors` crate. `import` is a host-only, offline authoring command — it
   never runs in CI and never touches a device/runtime crate, so a malformed or hostile input file can
   never affect a build.

## Consequences

- No ONNX Runtime, PyTorch, `tract`, or other native/foreign inference stack is ever linked into a
  device crate; the entire inference engine is auditable, from-scratch Rust under this project's design
  control, consistent with the "Zero SOUP at runtime" goal.
- A demonstrator built against Hugging Face weights and a production build against clinically-qualified
  weights are byte-identical in every crate except the committed `generated/models/<id>/package.json` —
  this is the central selling point for lowering MedTech prototyping cost without reopening software
  validation at industrialization time.
- The golden-vector self-test adds a small, bounded amount of startup work (not per-frame) in exchange
  for a concrete, auditable defense against silent numerical drift.
- `ModelPackage` schema changes are controlled the same way `TextPackage` changes are (ADR-003): they
  directly affect the validated runtime contract and require re-baking and re-verifying every committed
  package.
- Model complexity is deliberately bounded by v1's kernel set; teams needing larger architectures
  (recurrent layers, attention, int8 quantization) require a follow-up ADR rather than an unreviewed
  runtime extension.

> **Amended 2026-12-04.** The last amendment below (#169) adds a content-digest check at classifier
> construction, brings `sha2` into the device path and removes the runtime's unchecked constructor.
> It supersedes the statements above and in the #94 amendment that the weights are not checked.

> **Amended 2026-12-04 (#182).** The last amendment below makes the application state the model it
> approves. It supersedes "zero change to application source" in point 2 and in the consequences,
> and the statement of the #169 amendment that the application states no expected digest.

## Amendment 2026-12-04: a model path for targets with no allocator (#94)

The generated `ModelPackage` of point 2 is built from `Vec` and `String` at every start, which a
target with no allocator cannot do. A parallel static form now exists, following
[ADR-024](ADR-024-no-allocator-text-path.md); the heap form and the committed evidence are unchanged.

- A new governed crate, `crates/trustsc-ml-static` (`#![no_std]`, no `alloc`, no dependency),
  holds `StaticModelPackage`, its allocation-free `validate()`, the kernels, and
  `StaticClassifier1D`, which accepts only a validated package and re-runs the golden vectors.
- The kernels of point 3 now live there, and `trustsc-ml-runtime`'s `Classifier1D` calls them: the
  arithmetic is written once. Validation is written twice.
- `trustsc_build::ModelPackage::emit_static()` generates
  `pub static MODEL: StaticModelPackage`, every `f32` emitted from its bit pattern.
- `core` has no exponential, and a math library would be new SOUP. The static classifier therefore
  takes the `exp` used by `Sigmoid` and `Softmax` as an argument, supplied by the platform. The
  golden self-test runs through it, but samples only the golden inputs: an `exp` that matches there
  and differs elsewhere is not detected, so the integrator has to qualify it.
- The self-test of point 4 detects a changed weight only where a golden output changes. In a
  one-off exhaustive survey of `eeg-demo` single-bit flips, 2394 of 6240 passed it. It is not an
  integrity check of the weights, on either path; `package_sha256` is not recomputed at run time.
- Scratch buffers are sized by const generics and live on the stack. Stack use has not been
  measured on target hardware, and no target has been run on.

Evidence: CI builds `trustsc-ml-static` for `thumbv7em-none-eabi`; `tools/trustsc-alloc-check`
checks that static validation, self-test and prediction allocate nothing, that both paths give
bit-identical outputs for `eeg-demo`, that both refuse a chosen weight bit flip, and that both
validators refuse a sample of broken packages (a sample, not a proof of equivalence). No example
application runs the static path.

## Amendment 2026-12-04: the package content is verified when a classifier is constructed (#169)

The golden self-test is a determinism check, not an integrity check: it missed about 38 % of the
single-bit weight flips of `eeg-demo`. Both paths now recompute the package's content digest.

- **Check.** `Classifier1D::new` and `StaticClassifier1D::new` compute SHA-256 over the content they
  were handed and refuse a package whose `evidence.package_sha256` differs, before the self-test.
  The heap path returns a `ValidationError` coded `ModelDigestMismatch`, the static path
  `ModelError::DigestMismatch`. The static computation is `no_std` and allocates nothing.
- **One definition.** `trustsc_ml_static::content_sha256` is used by the authoring compiler and by
  both paths. It is a length-prefixed binary form of the model id, dtype, input and output
  dimensions, labels, layers, tensors (id, shape, bits), golden vectors, toolchain id, recipe digest
  and weights-source digest. It replaces the earlier text form, which relied on Rust's `Debug`
  output and on unescaped separators. Every package must therefore be baked again: a package from
  the earlier baker is refused. The committed `eeg-demo` digest changed; its content did not.
- **No unchecked constructor.** `Classifier1D::from_validated_package` is removed. The authoring
  compiler, its only non-test caller, runs the shared kernels directly. A classifier is kept and
  reused for the per-frame predictions.
- **SOUP.** `sha2` (no default features) is now part of the device path of `trustsc-ml-static`, as it
  already is for text packages (ADR-010). "Zero SOUP" in this ADR's title refers to the inference
  arithmetic: no third-party code computes a prediction, but third-party code decides whether a
  package is accepted.
- **Load time only.** There is no periodic check. The digest is read once per construction; hashing
  in the frame loop would add per-frame work whose timing has not been measured on any target, and
  it would still leave the interval between two checks. An integrator whose risk analysis needs
  re-verification can construct a new classifier from the same package at a time of its choosing,
  which repeats the digest and the self-test.

Detected at construction: any difference between the covered content and the recorded digest,
including any single-bit change of a weight, a bias or the recorded digest itself.

Not detected:

- a change to the package's memory after construction, to the classifier, its stack buffers, the
  input samples, the code or the platform's `exp` outside the golden inputs;
- content and digest changed together, and a different, self-consistent package in the place of the
  intended one: the digest is unkeyed and the application states no expected digest;
- a wrong or unqualified model that was baked as intended.

Evidence: `tools/trustsc-alloc-check/tests/static_model.rs` flips each of the 6240 weight and bias
bits of `eeg-demo` in turn and requires the typed refusal on both paths, with no allocation on the
static one; it also requires the heap and static forms to have the same digest. CI builds
`trustsc-ml-static` for `thumbv7em-none-eabi`. The time of the check has not been measured on a
target.

## Amendment 2026-12-04: the application pins the approved model (#182)

The check of #169 compares a package with the digest the package itself records, so another
self-consistent package, or content and digest changed together, was accepted.

- **Approval.** `ModelApproval { sha256 }`, defined in `trustsc-ml-static` (`no_std`, no
  allocation), names the one accepted model by the content digest defined above. It plays the part
  of the screen's package approvals (ADR-010), with one difference: a screen's approvals are
  generated when it is compiled and committed in its package, whereas a model's is written by hand
  in the application's source. Generating it from the `package.json` the build embeds would approve
  whatever that file holds.
- **Required.** `Classifier1D::new(package, approved)` and
  `StaticClassifier1D::new(validated, approved, exp)` take it; there is no constructor without it.
  This breaks source compatibility.
- **Refusal.** The recorded digest is checked first, as before. Intact content whose digest is not
  the approved one is then refused, before the self-test: `ModelError::NotApproved` on the static
  path, a `ValidationError` coded `ModelNotApproved` on the heap path. The digest is computed once.
- **Change control.** Point 2 still holds for the runtime and the application's code, but replacing
  the model now requires changing the approved digest in the application's source, which is
  intended: it makes a model change a reviewed change of the application. The digest also covers
  the toolchain id and the recipe and weights-source digests, so any re-bake that changes one of
  them needs a new approval.

With the approval held apart from the package, a substituted package and content changed together
with its recorded digest are now refused at construction. Still not detected:

- a change to the package's memory after construction, to the classifier (which holds no copy of
  the digest to compare again), its stack buffers, the input samples, the code or the platform's
  `exp` outside the golden inputs. There is no periodic check, for the reasons given under #169;
- the approval changed together with the package, by anyone who can change the software image:
  digest and approval are unkeyed and nothing here authenticates the image;
- an application that derives the approval from the package it loads, for instance from its
  `evidence.package_sha256`. The type cannot prevent this; it is for review to refuse;
- a wrong or unqualified model that was approved as intended.

Evidence: unit tests of `trustsc-ml-static` and `trustsc-ml-runtime`, and
`tools/trustsc-alloc-check/tests/static_model.rs`, which require a resealed, structurally valid
package to be refused as not approved on both paths, with no allocation on the static one.
`examples/class_c_monitor` pins `eeg-demo`.
