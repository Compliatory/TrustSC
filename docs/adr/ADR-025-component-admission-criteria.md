# ADR-025: Component admission criteria and the component inventory

## Status

Proposed; [amended 2026-12-05](#amendment-of-2026-12-05-185). Refines [ADR-015](ADR-015-widget-organization-principles.md). Implements
Compliatory/TrustSC#113.

## Context

ADR-015 says the widget set is closed and that extending it takes an ADR. It does not say what a
component must supply to be accepted, and the existing components were each added for an immediate
need, so they do not hold the same set of properties. Nothing records which holds which. A screen
author reads the dictionary as one promise; an entry that silently lacks a property is a gap nobody
was told about.

## Decision

A component is held to twelve criteria. Their state, per component, is recorded in
[`docs/dsl/component-inventory.json`](../dsl/component-inventory.json), whose shape is
[`docs/dsl/schemas/component-inventory.schema.json`](../dsl/schemas/component-inventory.schema.json).

**Floor.** AC-01, AC-02, AC-04 and AC-05. A component that misses a floor criterion is not in the
dictionary at all; a floor criterion is never `partial` or `unmet`.

**Component status.**

| Status | Meaning |
|---|---|
| `admitted` | in the dictionary, every criterion `met` or `not-applicable` |
| `provisional` | in the dictionary, floor met, at least one other criterion `partial` or `unmet` |
| `proposed` | not in the dictionary yet; asserts no criteria |
| `declined` | considered and refused, with a reason |

**Criterion status.** `met` names repository paths as evidence. `partial` and `unmet` say what is
missing and name the issue or issues that close it. `not-applicable` gives a reason and is allowed
only for AC-05 to AC-08. A local extension (a component the contract pinned by
`medui-conformance.toml` does not define) is never `admitted`.

### AC-01 Contract status

The component, its fields and its closed named values are defined by the MedUI commit pinned in
`medui-conformance.toml`, or the entry is labelled a local extension. A local extension is no part
of a conformance claim.

### AC-02 Closed grammar and governed schema

The compiler accepts a closed field set for the component, every field has a domain and every
enumerated value belongs to a closed set, and the compiler's tables agree with the pinned
specification tables. The compiled form is a variant of `CompiledNodeKind` in `trustsc-ui`, so
nothing outside that schema can be expressed. A reference to a colour token, text run, template,
glyph set or image that cannot be resolved is refused with a typed error before the node is drawn.
A construct the compiler resolves entirely (`Row`) has no variant of its own; everything it
resolves into must be a compiled node that meets this rule.

### AC-03 Declared worst-case cost

The component states its worst-case vertices, indices and draw commands as a function of its
compiled fields alone, through one function that the build and the runtime share, and a screen
whose total exceeds its declared budget is refused.

### AC-04 Governed draw path

The component is drawn only from its compiled node, governed bindings (`ScreenBindings`,
`ScreenTextLayout`) and baked packages. Per-frame geometry goes into storage sized before the first
frame. Content that does not fit is refused with a typed error, never truncated or substituted. The
adapter performs the Vulkan recording; moving geometry into a governed draw list is tracked under
AC-03 by the draw-list issues and is not a precondition of this criterion.

### AC-05 Bounded binding

A component that draws a value supplied at run time receives it through `FrameInputs` (or, for
`Clock`, the platform clock). Storage is fixed when the bindings are built, and every length,
count, index and character set is bounded and refused when exceeded. A finite sample outside a
display range may be drawn at the rail it overshot (`SignalTrace`); this applies to continuous
samples only. Whether a value is *plausible*, and how a non-finite, stale or saturated value
appears, is AC-07.

### AC-06 Interaction

An actionable component defines its hit region, resolves a press to itself and to a closed action
or event, respects paint-order occlusion, carries a `requirement` when the action changes device
state, and can be operated without a pointer through a compiled focus order.

### AC-07 Interaction and data-quality states

The component has a compiled appearance for each state that applies to it (disabled, focused,
pressed, invalid) and, when it shows a bound value, for valid, not yet supplied, stale, invalid and
out of range. A non-finite value is refused or shown as invalid. No two states differ by colour
alone, and a non-valid state cannot be mistaken for a reading.

### AC-08 Rendered verification

A committed screen holds at least one golden-referenced instance that `--verify-ui` checks in CI,
and the checks discharged on the component, and in which states, are documented. Together they fail
when the component draws nothing. Content the build fixes is also checked for its amount of ink or
its colour; content a scenario pins is checked against the pinned value; for content only the
application knows, the documented claim is the weakest one a host check can honestly make. A
component that draws a face of its own, containers included, is not exempt.

### AC-09 International text

Every string shown comes from an approved text key or a baked template, and its box is checked at
build time against every approved locale. The component declares its behaviour under a
right-to-left direction (mirrored, or not mirrored with the reason), and a locale-dependent value
takes its form from a per-locale baked template.

### AC-10 Tests

Unit tests of the compiled form and of each refusal, including a hand-assembled malformed instance;
an allocation check of its runtime path (`tools/trustsc-alloc-check` or equivalent); a rendered
pixel test of its content on lavapipe; a scenario step when it is interactive; and the pinned
upstream vectors that name it, run by this repository. `met` means all five.

### AC-11 Authoring and tooling

The component is documented in `docs/dsl/component-dictionary.md` and the MedUI authoring skill,
is described by the generated grammar file, survives the canonical serializer's round trip, is
offered by Studio's palette and inspector, is highlighted by the editor grammar, and has a gallery
instance in every state and approved locale.

### AC-12 Lifecycle records

The requirements the component satisfies and the hazards its failure modes relate to are recorded
in `software_development_file/` before it is admitted.

## Local extensions

**An entry is a local extension when TrustSC accepts or emits it and the release pinned by
`medui-conformance.toml` does not define it.** It takes one of four forms:

| Entry | Form |
|---|---|
| a component | `Component` |
| a field of a pinned component | `Component.field` |
| a member of a pinned field's closed set | `Component.field=Member` |
| a diagnostic | `TRUSTSC-X###` |

Three places record it and must agree on the entry and its proposal:

1. `medui-conformance.toml`, in the `local_extensions` key of the consumer manifest, an array of
   `{ entry, proposal }` written as inline tables on one line (MEDUI-DEC-010, pinned schema). The
   `proposal` is a `https://github.com/Compliatory/MedUI/issues/N` or `/pull/N` URL or a
   `MEDUI-DEC-NNN` record of the pin; nothing else is valid, and no entry may begin with `MEDUI-`,
   repeat, or name something the pin defines.
2. The [local dictionary extensions table](../dsl/conformance.md#local-dictionary-extensions).
3. The component inventory: a component by `"contract": "local-extension"` and `proposal`, any other
   entry by a row of `localEntries`.

An entry that no MedUI issue, pull request or decision proposes has the proposal `none` in the
table and the inventory and is left out of the manifest, because a reference there must be real.
That is the honest fallback, not a state to leave: the maintainer files the proposal upstream and
the reference is then written in all three places.

A local extension is no part of any conformance claim. Neither it nor a component owning a local
entry is `admitted`, and both cite the table, and a local component also the manifest, as AC-01
evidence. It is promoted by the re-pin that defines it, which removes its three labels in the same
change (MEDUI-DEC-010 item 6). A local diagnostic is declared in `diagnostic::local_code`, never takes a `MEDUI-E` number
and is printed unchanged by the shared diagnostic envelope, although the pinned envelope schema does
not admit it. A name that is neither pinned nor labelled gets the code any unknown name gets
(`MEDUI-E011`, `MEDUI-E013`, `MEDUI-E034`).

The checks are split by what each can see. `trustsc-docs-lint` refuses disagreement between the
three places, a proposal that is not a valid reference (or `none`), a manifest declaration of an
entry with no proposal, a leftover `# local-extension:` comment, a declaration the compiler does not
accept, an unlisted local diagnostic and a label on a component the inventory records as `pinned`.
It has no pinned specification: the shared-conformance test reads the manifest key and the `none` rows of the table, sets those
entries aside before comparing the compiler's tables with the specification, and refuses a
declaration of an entry the pin defines. `trustsc-conformance-support` validates the manifest
itself, and every pinned manifest case, against the schema and the MEDUI-DEC-010 rules.

## The check

`cargo run --locked -q -p trustsc-docs-lint -- check` validates the inventory against its schema
and refuses: a set of `admitted` and `provisional` components that differs from the compiler's
`widget_catalog()` plus `row_schema()`; criteria that differ from the `### AC-NN` headings above; a
floor criterion that is `partial` or `unmet`; a `not-applicable` outside AC-05 to AC-08 or without
a reason; a `met` without evidence; an evidence path that does not exist; and a component status
that its criteria contradict. The linter takes the names by depending on
`trustsc-ui-dsl-authoring`: a `tools/` crate may depend on a governed crate
([ADR-005](ADR-005-pure-rust-project-boundary-and-dependency-policy.md)), so no exported name list
can drift from the compiler.

The linter checks that a claim is well formed and that its evidence files exist. Whether a file
actually supports the claim remains a review judgement.

## Amendment of 2026-12-05 (#185)

This record stays Proposed.

**What "name the issue" means.** A `partial` or `unmet` entry names an **open** issue of this
repository that owns the gap. A closed issue, or an epic that no longer tracks it, does not. The
change that closes an owning issue updates the entries naming it. `trustsc-docs-lint` is offline and
checks the `#NNN` form only, so that the issue is open and owns the gap remains a review judgement.

**The inventory did not meet this.** Its entries named closed issues (#64, #75, #86, #111, #115) and
many notes said that no issue was filed. They now name #197 (AC-06) and #198 to #204 (AC-03, AC-07 to
AC-12, one issue per criterion). Notes that said a component was missing from the generated grammar
file were out of date and are corrected. The AC-10 notes no longer say that the pinned
rendered-profile vectors are not run, which #75 made untrue as a general statement; which vectors
name each component has not been re-audited.

**Known disagreements, not resolved here:**

- AC-08 asks for at least one golden-referenced instance and exempts no container, yet `Column`,
  `Grid` and `Overlay` are recorded `met`: the only golden reference of
  `examples/container_layout` is on an `Image`, and their backgrounds get `chrome_color` only. `Row`,
  in the same position, is `partial`. **Open:** mark the three `partial`, or reword AC-08 so that a
  chrome check of the background counts. Until then, do not read those three `met` entries as meeting
  AC-08 as written.
- AC-03 asks for one cost function shared by build and runtime. `trustsc::screen_draw_cost` is called
  by the renderer's constructors only. No component records AC-03 as `met` (#198).
- AC-12 asks for requirements and hazards before admission. It is `unmet` for every component, which
  is consistent with their `provisional` status (#204).
- AC-06 asks that an actionable component can be operated without a pointer. No button could be
  when this was written. See the decision below.

**Keyboard operation (decided 2026-12-05).** Some target devices have a keyboard and others do not.
Operating buttons by keyboard is therefore **required**, so AC-06 stays as written, and nothing may
depend on a keyboard being present. **Implemented by #197**
([ADR-027](ADR-027-bounded-input-and-critical-action.md), amendment on keyboard operation): the
AC-06 entries of `Button`, `CriticalButton` and `TextInput` are `met`. The focus order is the
compiled node order of the controls the pointer can reach; no author can declare another.

## Alternatives considered

- **Admit only when all twelve are met.** Several criteria wait on work that does not exist yet, so
  nothing could be admitted or added until all of it landed.
- **No floor.** An allocating or truncating draw path would be acceptable as long as it was
  recorded.
- **Treat the existing components as compliant.** The bar would mean "whatever exists".
- **Generate the inventory from source.** Most criteria need judgement; the mechanical half is
  gated instead.

## Consequences

- The existing components are audited, not grandfathered: all are `provisional`.
- Adding a component to the compiler without recording it here fails CI.
- The judgement half of the inventory is maintained by hand and can be wrong where the linter
  cannot see.
- This record changes no runtime behaviour and no generated artifact, and establishes no
  certification or production-readiness claim.
