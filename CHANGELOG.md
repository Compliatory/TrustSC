# Changelog

Written for a reader deciding whether a version does what they need, and for an auditor asking what
changed between two artefacts they hold. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Entries name the issue or pull request
that owns the work, because it carries the reasoning and this file carries the outcome.

## [Unreleased]

### Changed

- Keyboard operation follows `MEDUI-PROFILE-KEYBOARD` version 1 (MEDUI-DEC-017, #249): the 32
  `keyboard-*` vectors of the pinned MedUI run against `InputResolver` and agree (CI, `trustsc`,
  `shared_keyboard_vectors`); the profile is **not claimed** in `medui-conformance.toml` (the
  maintainer's decision, #241). `InputEvent::Key` gains `repeat` and `modified`, as MduX's
  `KeyEvent`. Behaviour that changed: an Enter with a repeat or a modifier (Shift included) going
  down arms and commits nothing, a modified Enter release never activates and withdraws the arm, an
  overflowed batch no longer lets a text input's Enter commit, and a pointer release clears a key
  arm. The winit adapter now forwards the repeat of caret movement and deletion only:
  a held character, Space, Tab or Escape no longer repeats (it did, against the profile). Shift+Tab
  stays as it was, a maintainer decision (ADR-027 amendment). No committed evidence changes.

- The interoperability audit records TrustSC's position on each limit that MduX `v0.9.0` lists
  (#252): MduX#420, #422, #425, #426, #427, #428, the vi-VN and ru-RU drafts (#401) and the
  layout containers. Documentation only; no outcome, probe or record changes.

- The interoperability comparison probes input, rendered frames and evidence envelopes (#253):
  `scripts/interop/run.py --render` (the job passes it, on lavapipe; `--update` requires it) renders
  the common reference screen with both projects and records the frame size, the colour of the two
  backed rows, the two button faces and the surface, whether the logo's pixels are those of its
  source, and what each side emits as evidence (MduX 32 envelope rows, TrustSC none). Without
  `--render` the two new sections are skipped and said so. The `input` section bakes a pointer
  scenario with `mdux-scenariobake` and gives the pixels it resolves to TrustSC's press resolution
  (new run mode `reference_screen --input-probe=X,Y[;X,Y...]`, no window or device), records
  which directives MduX's scenario format bakes and whether MduX has keyboard operation of buttons
  (not at `v0.9.0`; `develop` has it, MduX#433). 17 probes are new (a total of 352 with `--render`),
  each classified in `expected.json` (#219, #223, #224, #225, #226, #249 and the new #264, #265).
  The audit's coverage statement is updated.
- The text budget follows MEDUI-DEC-012 (#247): the shared-conformance test reads `lineMetrics` and
  `textMeasurements` and judges the six `LAYOUT-TEXT-BUDGET-*` cases (all pass; 97 pass, 25 known
  failures, 5 not judged). The compiler checks a keyed text node once against the worst number of
  lines and the largest line height over the locales, `(lines - 1) * lineAdvance + lineHeight`,
  instead of each locale's own height (a box that fits every locale alone but not that worst case is
  refused; no committed screen is affected). `TextRunMeasure` gains `line_advance` and `line_height`
  and `trustsc_ui_dsl_authoring::check_supplied_text_budget` applies the contract's arithmetic to
  supplied measurements. The decision is in the ADR-010 amendment of 2026-12-06.
- The line-break rule follows MEDUI-DEC-012 (#246): spaces that start a text are kept in its first
  piece instead of being refused (`BreakError::LeadingSpace` and the `WrapMalformed` refusal of a
  value beginning with a space are gone), a text of spaces only is one empty line, and a break
  after `-` needs a word scalar on both sides (`a\t-bc` no longer breaks). All 26
  `conformance/text/` vectors run in CI (`trustsc-text-authoring`, `shared_text_vectors`). No
  committed package, screen or evidence changes.
- The shared-conformance test now runs `expected.compiled` (MEDUI-DEC-009, #243) for every valid
  case that carries it: the resolved `surface` and the node set (id, kind, rectangle) are compared
  exactly, the paint order only between nodes that overlap, and the goldens as a set keyed by node
  with each node's checks exactly as the contract lists them (de-duplicated, in the order `Bounds`,
  `ColorHash`). Sources still refused (#238) were already listed; the authored order of a golden's checks
  differed (`SAFETY-GOLDEN-SELECTION`) and was listed under #244.
- The compiler de-duplicates the checks of a node's golden and emits them in the canonical order
  `Bounds`, `ColorHash` whatever order or repetition the source wrote (MEDUI-DEC-009, #244), so
  `cv_check: [ColorHash, Bounds]` compiles to `[Bounds, ColorHash]`. 91 of the 127 compiler cases
  pass, 25 are known failures and 11 are not judged. No committed screen is written with another
  order: no compiled package, screen digest or verification file changes.
- The manifest declares local extensions with the `local_extensions` key of MEDUI-DEC-010 (#245)
  instead of `# local-extension:` comments. `trustsc-conformance-support` now applies the rules the
  schema cannot state (an entry the pin defines, refuses or reserves, a grammar name, a member on a
  field that is not a closed set, a repeated entry, an unknown `MEDUI-DEC-NNN`): all 35
  consumer-manifest contract cases run and agree, and `NOT_JUDGED_UNTIL_245` is gone. Three codes
  are declared with a valid proposal (`TRUSTSC-X003` and `X004` cite `MEDUI-DEC-015`, `X008` cites
  `MEDUI-DEC-011`; the pin registers their conditions as `MEDUI-E055`, `E036` and `E072`, which
  #239 and #240 will emit instead). `TRUSTSC-X001`, `X002`, `X005`, `X006` and `X007` have no MedUI
  issue, pull request or decision, so they are listed with the proposal `none` in
  `docs/dsl/conformance.md` and the component inventory and left out of the manifest instead of
  carrying an invented reference; `trustsc-docs-lint` enforces that split and refuses an invalid
  proposal. No compiler or generated outcome changes.
- The MedUI pin is the `0.4.0` candidate, `0872dfa` (MEDUI-DEC-009 to 018; was `0.3.0`, `401bdcb`;
  #237, which stays open: the evidence at the exact SHA is upstream work). The shared-conformance
  gate reads the four new case inputs (`imageSizes`, `charsets`, `textMeasurements`, `lineMetrics`)
  strictly instead of failing on them, but no check uses them yet, so a case carrying one that
  cannot be judged is reported as not judged and never as passed. Of the 127 compiler cases 91
  pass, 25 fail and 11 are not judged; each of the 36 is listed with the open issue that owns it
  (#238, #239, #240, #247) with the report it was reviewed with, the run fails for an unlisted failure, a listed case that passes and a listed case that reports anything else,
  and the registered codes the compiler does not declare yet (`MEDUI-E036`, `E037`, `E055`, `E072`,
  `E073`) are listed the same way. `Column`,
  `Grid` and `Overlay` are defined by the contract now and are no longer labelled local extensions.
  The schema validator of `trustsc-conformance-support` gains `contains` and the four new patterns,
  and the spec table reader accepts a component cell naming several components and a `(default)`
  member. No compiler or generated outcome changes.
- The interoperability comparison reads the 0.4.0 corpus through both tools, while MduX `v0.9.0`
  still pins `401bdcb` itself: `pins.toml` documents that pin and `run.py` checks it. 66 of the 100
  new corpus probes differ and each names its cause in the record; 44 are MduX not yet following
  0.4.0 (#257). Existing probes are unchanged but TrustSC's manifest.
- The interoperability comparison is pinned to MduX `v0.9.0` (`3c9405b`), whose own MedUI pin is
  the same `401bdcb`. The comparison result is unchanged: all 235 probes equal the record, which is
  byte-identical. MduX `develop` is not pinned: it adds keyboard operation, which no probe observes
  (#251).
- The interoperability comparison no longer counts the tool version written into `report.json`
  (MduX `toolVersion`, TrustSC `toolchain_id`), so a release that only changes a version number
  leaves the job green; everything else in a report is still compared (#250).
- The MedUI pin is `0.3.0` (`401bdcb`, tagged `v0.3.0-rc.2` and `v0.3.0`; #234), and the
  interoperability comparison is pinned to it and to MduX `df47915` (moved to `v0.9.0`, see below). No
  compiler outcome changes.
  The RENDERED profile, now `stable` upstream, gains two R02 vectors. The new rule that the evidence
  envelope's `configuration` token bind ground, threshold and check parameters is not met yet (#235).
- Buttons and critical buttons can be operated by keyboard (#197, ADR-027 amendment, Proposed).
  Tab and Shift+Tab now walk every button and text input the pointer can reach, in node order,
  from no initial focus; Enter activates the focused button on release, with the same trace and
  audit record as a pointer press; a held Enter acts once, in a text input too. The focused button
  has a light and a dark band inside its face, clear of the label. Nothing requires a keyboard,
  pointer behaviour is unchanged and touch is still not handled. **A screen whose button leaves no
  room for the bands is now refused by the Vulkan renderer.** API, source-breaking:
  `InteractionSnapshot` has a `focused_button` field, `InputResolver::focused_node` can name a
  button, and an adapter has to queue `KeyKind::Up` for `Commit` and filter its auto-repeat.

- Button labels are drawn in the colour paired with their face: dark (the `TopbarBackground` colour)
  on `Title`, `ScoreDigits`, `Nominal`, `Alert`, `Fault` and `Neutral`, near-white as before on
  `TopbarBackground` and `PrimaryAction` (#191). Near-white failed the 4.5:1 `text_contrast` check on
  light faces. Face colours and the check are unchanged. A pressed `Button` with a dark label is
  darkened to 85 % instead of 80 %. `examples/endoscope_monitor` now passes `--verify-ui`; its screen
  package and verification file are committed and checked in CI.
- `text_presence` is observation profile `trustsc.local/glyph-area-coverage` version 3: the accepted
  ink is what the locale's baked run paints, no longer a figure derived from the box height, so
  correct text in a box much taller than the font passes (#190). The band is narrower than before,
  but only the amount of ink is compared, not its position or shape; text differing very little from
  its background (below about 34/255 on every channel) can now fail. API: `FrameExpectations::with_run_ink`
  replaces `with_glyph_count` and `with_line_count`; `coverage_band_for_glyphs` and
  `coverage_band_for_lines` are removed. The committed verification files are re-baked; earlier
  results keep their meaning.
- `golden_bounds` is observation profile `trustsc.local/ink-in-bounds` version 2: outside the golden
  rectangle it no longer counts pixels inside another node that is not a `Panel`, so an abutting
  control's ink no longer fails a correct one (#189). It consequently no longer sees an overflow or a
  displacement into such a node. The committed verification files are re-baked; version 1 results
  keep their meaning.

### Added

- The maintainer's decisions of 2026-12-05 on ADR-025 to ADR-031 (#185), prepared by a
  [review](docs/governance/proposed-adr-review-025-031.md): ADR-028 and ADR-031 are Accepted and
  ADR-030 is Accepted as direction only (no shaper chosen, nothing implemented, no locale approved).
  ADR-025, 026, 027 and 029 are amended and stay Proposed. The halt policy is an integrator
  obligation, recorded in the SDD and the risk file. Keyboard operation of buttons is required, and
  nothing may depend on a keyboard being present (delivered below, #197). `TRUSTSC-X008` is to cover every
  `CriticalButton` (#196, delivered below). Component inventory gaps now name open issues
  (#197 to #204).
- [Review sheets](docs/verification/locale-review/README.md) for a native-reader review of the
  `vi-VN` and `ru-RU` strings, with a test that fails when a sheet and its sources differ (#184).
  No review has taken place: both locales remain unreviewed placeholders, not approved for clinical
  use.
- `examples/endoscope_monitor`, TrustSC's equivalent of the MduX endoscope monitor screen, and the
  [comparison of the two projects' evidence](docs/parity/evidence-comparison.md) (#183). Its
  `--verify-ui` run failed at first (#189, #190, #191, all changed below).
- An application states the model it approves (`ModelApproval`, the package's content digest), and
  both classifier constructors refuse any other package, including a self-consistent one:
  `ModelError::NotApproved` on the static path, a `ValidationError` coded `ModelNotApproved` on the
  heap path (#182). The check runs at construction only.

### Changed (source-breaking)

- **Screens that compiled before can now be refused:** `@safety_critical` on a `Label`, `Clock`,
  `Image`, `SignalTrace` or `VulkanViewport` is `MEDUI-E070`, since these take no `requirement`
  (#188). To migrate, remove the annotation; a positioned node keeps its `Bounds` reference.
  **Evidence lost:** no `.medui` source can now ask for `ColorHash` on a `Label`, so no compiled
  screen owes `tint_composition`, `--medui-evidence-out` writes no envelope for any of them, and CI
  no longer validates a rendered envelope. The NeuroSense 500 `patient-id-caption` loses its digest
  and tint checks. The `MEDUI-PROFILE-EVIDENCE` claim is unaffected: it covers the aggregation
  function only.
- **Screens that compiled before can now be refused:** `TRUSTSC-X008` covers every `CriticalButton`,
  annotated or not, so no later node may cover one, even partially, for example a later `Overlay`
  branch or background (#196, ADR-029). Before, such a cover compiled without a diagnostic and took
  the presses, so a `TriggerHalt` control could never be requested. To migrate, move or resize the
  later node, or declare it before the button.
- **Screens that compiled before can now be refused:** a field written twice on a component or
  container is `MEDUI-E010` at the repetition, even with the same value (#181). Before, the last
  value silently won, while the MduX reference reads the first, so one source could compile to two
  screens. To migrate, keep one of the two lines: the last one preserves what TrustSC compiled.
- **`Classifier1D::new` takes the approval:** `new(&package, approved)`. There is no unpinned
  constructor.
- **`StaticClassifier1D::new` takes the approval:** `new(validated, approved, exp)`.
- **`ModelError::NotApproved` is added** (an exhaustive `match` must handle it).
- To migrate, write the reviewed model's `package_sha256` (from its `report.json`) into the
  application source with `ModelApproval::from_hex`. Do not derive it from the loaded package. A
  re-baked model is refused until this value is updated.

## [0.8.0] - 2026-12-04

The first release of this repository. The version number matches that of the sibling project MduX;
TrustSC has no 0.1.0 to 0.7.0 releases. Every workspace crate carries 0.8.0.

**This release is not certified, claims conformity with no standard and is not ready for
production use in a medical device.** Read "Known limitations" before relying on any part of it.

### What the SDK contains

- **Governed crates** (`crates/`, pure Rust, `#![forbid(unsafe_code)]`): device and safety-class
  model, governance records (requirements, hazards, verification cases, problem reports, traceability
  and audit trail), UI and frame model, text packages and bounded layout, image packages, machine
  learning model packages and inference, a draw list, and rendered-check arithmetic. The text, model
  and draw paths for targets with no allocator are built for `thumbv7em-none-eabi` in CI.
- **`.medui` screens**, compiled at build time only: `Row`, `CriticalButton`, `Button`, `Label`,
  `Clock`, `NumericDisplay`, `StatusIndicator`, `Image`, `TextInput`, `VulkanViewport`,
  `SignalTrace`, and the local extensions `Column`, `Grid` and `Overlay`.
- **Presentation adapter** `trustsc-vulkan-winit`: Vulkan and windowing, offscreen rendering,
  headless smoke runs, `--verify-ui` and `--manual-capture`.
- **Host tools** (`tools/`): font, image, shader, model and screen bakers with `bake`/`verify`,
  `trustsc-medui-check`, MedUI Studio, the manual generator and the documentation lint.
- **Committed evidence** under `generated/` and the shader directory, re-verified byte by byte in CI.
- **Documentation**: a clause-reference corpus of original prose for IEC 62304, ISO 13485,
  ISO 14971, IEC 62366-1, IEC 81001-5-1 and IEC 60601-1-8, software development file templates and
  their filled-in versions, the SOUP register and the ADR trail.
- **Examples**: `hello_world`, `container_layout`, `class_c_monitor` (NeuroSense 500, a fictitious
  monitor), `class_b_device` and `class_c_vulkansc_device`.

### Added

Changes from the work toward parity with MduX (#64, pull requests #126 to #179).

- Component admission criteria and a linted, machine-readable component inventory; local extensions
  to the MedUI dictionary are labelled and checked (#126, #127).
- The shared `MEDUI-PROFILE-RENDERED` and `MEDUI-PROFILE-EVIDENCE` version 1 profiles, locally
  versioned `trustsc.local/*` observation profiles for the `--verify-ui` checks, the
  `extent-equality`, `tint-composition` and `region-painted` checks, a derived evidence envelope,
  and validation of the consumer manifest against the pinned schema (#128 to #134).
- Compiled screens committed as canonical packages with a digest, bound to the font and image
  packages they were compiled against; a locale tag grammar (#135 to #137).
- Verification obligations enumerated independently of the checks that ran, and a pixel-free
  `verification.json` committed per screen and per scenario (#138 to #140).
- Model packages as `const` data for targets with no allocator (#141).
- Bounded input: integer coordinate mapping, a bounded platform queue, press resolution in the
  governed crate, a traced critical action returned to the host, bounded text editing, and a proof
  that the input path allocates nothing after construction (#142 to #149).
- `trustsc-draw`: a draw list with caller-owned storage, rounded rectangle, border, line, arc, ring,
  clip and opacity. The renderer uses it for panels, button and input faces and the caret (#150 to
  #155).
- `Column`, `Grid` and `Overlay` containers, nested to four deep, with paint order following hit
  order and protection of golden-referenced nodes (#156 to #160).
- Multi-line static text broken at build time with a line-count budget; `vi-VN` and `ru-RU` locales
  with placeholder strings; a checked font charset; ADR-030 on script support (#161 to #163).
- `docs/dsl/grammar.json`, `trustsc-medui-check --explain` and `--dump-ir`, recipe JSON Schemas, a
  generated tool manifest, and the IEC 60601-1-8 corpus module (#164 to #168).

### Changed

- `trustsc.local/glyph-area-coverage` is version 2: it takes the line count into account (#173).
- `trustsc.local/ink-containment` is version 2: ink spilling onto a panel is counted (#177).
- `trustsc.local/chrome-colour` is version 2: a panel is not sampled under a later panel (#160).
- Toolchain identifiers of the image and screen bakers, and the `tool_version` of verification
  reports, follow the crate version.

### Fixed

- A refused `FrameInputs` write allocates nothing (#174).
- The `.medui` parser no longer accepts input it does not use (#176).
- A model package whose content does not match its recorded digest is refused at load (#178).
- Audit events recorded during a windowed run can be handed to the host (#179).

### Breaking / migration

There is no earlier release. These notes are for code built from an earlier state of the repository.

- **`FrameInputs` setters** (`set_number`, `set_status`, `push_row`, `push_sample`, `set_text`)
  return `Result<(), trustsc::realtime::FrameInputRefusal>`. `?` still converts into
  `ValidationError`; code that names that type as the setters' error, or reads its fields, must
  change. Messages for an unknown source no longer name the source.
- **`Classifier1D::from_validated_package` is removed.** Use `Classifier1D::new`, which checks the
  package.
- **`ModelError::DigestMismatch` is added** (an exhaustive `match` must handle it). The heap path
  refuses with a `ValidationError` coded `ModelDigestMismatch`.
- **The model digest format changed.** Re-bake every model package; an earlier one is refused.
- **`glyph-area-coverage` and `ink-containment` are version 2.** Re-bake committed verification files
  with `--bake-verification` and review the diff. A screen that passed `ink-containment` version 1
  may now fail.
- **The parser refuses `.medui` it used to accept**: unknown or repeated `layout:` entries, content
  after the layout block, annotation arguments other than `cv_check`, a field, `surface:` or layout
  entry without its `;`, a second `;`, an empty list element and a missing closing `}` (#176).
- **`@safety_critical` requires `requirement`** (`MEDUI-E070`) (#121).
- **The audit trail is bounded** to 4096 events by default (`ComplianceProgram::set_audit_capacity`).
  When full, the newest event is not retained and is counted. `App::with_audit_sink` receives the
  retained events recorded before the run and every event recorded during it. `MemoryAuditSink::default()` now
  equals `new()`: its sequence starts at 1, not 0.
- **Input closures** of `with_input`, `with_scenarios` and `run_scenario` return `AppDirective`;
  `WidgetEvent::CriticalButtonPressed` is replaced by `WidgetEvent::CriticalAction`. The adapter no
  longer executes `TriggerHalt`: the host must, and a screen declaring it with no input closure is
  refused at startup (#146).
- **Text editing**: `TextInputModel::new` takes `FieldBounds`, `apply` returns
  `Result<bool, EditRefusal>` and `caret()` returns `Option<usize>` (#147).
- **Pointer input is ignored** in a window whose aspect ratio is not exactly the authored one (#143).
- **A hand-written `CompiledScreenPackage` needs package approvals** to bind, and re-baking a font or
  image package requires re-baking the screens (#135, #137).
- **Locale tags** are validated; `--locales=` entries are not trimmed and empty entries are refused
  (#136).
- **`Row` children exceeding the row** are reported as `MEDUI-E051`, not `MEDUI-E052` (#158).

### Known limitations

**Status of the claims**

- No certification, no conformity claim and no production readiness. The manufacturer remains
  responsible for classification, risk management, validation, tool and SOUP qualification and its
  quality system. No clinical validation of any example, model, colour or wording exists.
- These ADRs are **Proposed**, not accepted, although most of what they describe is implemented:
  ADR-025, ADR-026, ADR-027, ADR-028, ADR-029, ADR-030 and ADR-031. ADR-030 (script support) is not
  implemented, and neither is the theming of the accepted ADR-023 (only its screen digest is).
- The IEC 60601-1-8 clause mapping is **not verified** against an authorised copy, and TrustSC has no
  alarm system. IEC 81001-5-1 clause numbering is provisional.
- Every component in the inventory is `provisional`; none is `admitted`.

**MedUI conformance** ([`medui-conformance.toml`](medui-conformance.toml))

- Claimed, against MedUI `0.3.0-rc.1` at `9a57f646`: the `syntax`, `semantics`, `layout` and `safety`
  capabilities, full diagnostic positions, and the `MEDUI-PROFILE-RENDERED` and
  `MEDUI-PROFILE-EVIDENCE` version 1 profiles.
- Not claimed: the INTERACTION, BINDING, PRESENTATION and PIXELS profiles, pixel equivalence, and the
  local extensions (`Column`, `Grid`, `Overlay`, `TRUSTSC-X001` to `X008`).
- The profile claims cover the arithmetic and aggregation functions run on the pinned vectors, not
  the `--verify-ui` checks or the derived envelope.
- No outcome-for-outcome comparison with MduX evidence envelopes on an equivalent screen has been
  made.

**Behaviour**

- A repeated field on a `.medui` component or container is silently last-value-wins.
- A container's `requirement` is not carried into the compiled package.
- `ink-containment` does not see a spill into an abutting non-panel node, or beyond its 8 px window.
- `vi-VN` and `ru-RU` strings are placeholders **not reviewed by a native reader**.
- Text shaping is one code point to one glyph: no bidirectional text, combining marks or OpenType
  shaping. A recipe without a charset could bake a script it would draw wrong.
- No Vulkan SC driver adapter: the Vulkan SC profile is only previewed on ordinary Vulkan.
- Draw costs are not declared for text, image, trace and waterfall passes.
- Model digests are unkeyed, no expected digest is pinned by the application, and the check runs at
  load only.
- The audit toolkit stores nothing durably: persistence, integrity, retention and timestamps are the
  integrator's, and events have no time.
- The windowed event loop has no automated test, and interactive input has not been exercised by
  hand.

**Open follow-ups**

- A repeated `.medui` field is still last-value-wins (#181).
- The application cannot pin the approved model digest (#182).
- Evidence outcomes have not been compared with MduX on an equivalent screen (#183).
- The `vi-VN` and `ru-RU` strings await native-reader review (#184).
- ADR-025 to ADR-031 await a decision (#185).
- Local extensions and ADR-023 are not agreed upstream in the shared MedUI contract.
- The ADR-030 follow-ups, and a decision on who writes the shaper.
- The unmet inventory criteria and the limits above.
