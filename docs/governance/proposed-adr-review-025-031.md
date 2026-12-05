# Review of the Proposed ADRs 025 to 031

Preparation for the maintainer's decision ([#185](https://github.com/Compliatory/TrustSC/issues/185)).
Written on 2026-12-04.

> **Decided on 2026-12-05** (maintainer, #185). The text below is the review as written before the
> decision and is not updated. ADR-028 and ADR-031 are Accepted; ADR-030 is Accepted as direction
> only; ADR-025, 026, 027 and 029 are amended and remain Proposed. Keyboard operation of buttons is
> required, with nothing depending on a keyboard being present (implemented since by #197). The status and amendment of each
> [record](../adr/README.md) say what was decided and what is still open.

**No decision had been taken when this was written.** All seven records remain `Proposed`. Each "Recommendation" below is
advice, and the maintainer may reject any of it. This document is not a regulatory record, approval
or certification.

The code read is that of the branch holding #182, #183 and #184 (pull requests #187, #192, #194),
which is ahead of the 0.8.0 release. Claims were checked against the sources named; "tests exist"
means a test was found, not that it was reviewed for adequacy. Nothing was tried on a real window,
keyboard or touchscreen.

## Summary

| ADR | Subject | Recommendation | Main reason |
|---|---|---|---|
| [025](../adr/ADR-025-component-admission-criteria.md) | Component admission criteria | Amend first | Gaps are assigned to closed issues; three `met` entries contradict AC-08 |
| [026](../adr/ADR-026-locally-versioned-observation-profiles.md) | Observation profiles | Amend first (small) | Two published ids are not recorded; the versioning rule for applicability changes is unclear |
| [027](../adr/ADR-027-bounded-input-and-critical-action.md) | Input and critical actions | Amend first | Halt policy open; a critical control cannot be operated by keyboard and can lose pointer input |
| [028](../adr/ADR-028-governed-draw-list-and-tessellated-primitives.md) | Draw list | Accept | Code matches; the limits are written down |
| [029](../adr/ADR-029-nested-containers-column-grid-overlay.md) | Containers and overlay | Amend first | An unannotated critical button can be hidden under an `Overlay` without a diagnostic |
| [030](../adr/ADR-030-script-support-and-locale-approval.md) | Scripts and locale approval | Accept as direction only | Nothing is implemented; the shaper choice stays open |
| [031](../adr/ADR-031-audit-trail-ownership-and-bounds.md) | Audit trail | Accept | Code matches; the limits are written down |

## Findings that matter whatever is decided

1. **A halt control can be covered.** This source compiles with no diagnostic
   (`trustsc-medui-check`: `OK S (2 nodes)`): an `Overlay` holding a `CriticalButton` with
   `on_press: TriggerHalt`, then an `Image` of the same size over it, neither annotated nor positioned.
   `TRUSTSC-X008` protects only nodes with a golden reference. The press then resolves to the image,
   so nothing happens.
2. **#188 is wider than its text.** Besides `Label`, `trustsc-medui-check` accepts
   `@safety_critical` without any `requirement` on `Clock`, `Image`, `SignalTrace` and
   `VulkanViewport` (checked on a modified copy of `neurosense.medui`).
   `crates/trustsc-ui-dsl-authoring/src/safety.rs` promotes `requirement` only for `Button` and
   `TextInput` among the kinds where it is optional. This touches no ADR under review.
3. **The component inventory points at closed work.** Its open gaps name
   [#64](https://github.com/Compliatory/TrustSC/issues/64), #75, #86 or #115 in `closedBy`; all are
   closed as completed. Many notes say "No issue is filed yet". The gaps are untracked, and
   `trustsc-docs-lint` cannot see it.
4. **Keyboard operation reaches no control.** `KeyCode` has no activation key
   (`crates/trustsc/src/input.rs`); keys move focus between text inputs and edit them. A `Button` or
   `CriticalButton` needs a pointer.

## ADR-025: Component admission criteria and the inventory

**Decides.** Twelve criteria per component, a floor of AC-01, 02, 04 and 05, four statuses, a
linted inventory, and three-place labelling of local extensions.

**Implemented.** `docs/dsl/component-inventory.json` and its schema; the checks in
`tools/trustsc-docs-lint/src/inventory.rs` and `local_extensions.rs`; the labels in
`medui-conformance.toml` (`Column`, `Grid`, `Overlay`, `TRUSTSC-X001` to `X008`). The linter's
refusals match the list in "The check". Every dictionary component is `provisional`.

**Code, data and text disagree**

- The record requires a `partial` or `unmet` entry to name "the issue or issues that close it". The
  entries name closed issues (finding 3). The linter checks the `#NNN` shape only.
- AC-08 requires "at least one golden-referenced instance" and says containers are not exempt.
  `Column`, `Grid` and `Overlay` are `met`, but the only golden reference of
  `generated/screens/ContainerLayout/package.json` is on `badge-mark`, an `Image`. Their
  backgrounds get `chrome_color` only. `Row`, in the same position, is `partial`.
- AC-03 asks for one cost function that build and runtime share. `trustsc::screen_draw_cost` is
  called by the renderer's constructors only. The inventory says so; no component meets AC-03.
- AC-12 says requirements and hazards are recorded before a component is admitted. It is `unmet`
  for every component. This is consistent with `provisional`.

**Open points**

| Point | Options |
|---|---|
| Who tracks the open gaps | (a) file issues and update `closedBy`; (b) allow a roadmap reference and say so in the record; (c) require open issues and check it outside the offline linter |
| AC-08 for containers | (a) mark the three `partial`; (b) reword AC-08 so that a chrome check of the background counts |
| Keyboard activation (AC-06) | (a) keep as a gap with an issue; (b) record it as out of scope for the intended devices, which needs a usability argument |

**Risk of accepting as is.** The record's central promise, that a missing property is visible and
owned, is already false in its own data.

**Recommendation: amend first.** The criteria are sound. State what "names an issue" requires,
correct the three AC-08 entries or the criterion, and file the missing issues. None of this needs
runtime code.

## ADR-026: Locally versioned observation profiles

**Decides.** Each `--verify-ui` predicate has an immutable `trustsc.local/<name>` id and version
with its arithmetic written down; only a predicate computing exactly a shared rule maps to it.

**Implemented.** `crates/trustsc-ui-verify/src/profile.rs`, `checks.rs`, `contrast.rs`,
`painted.rs`, `obligations.rs`; `envelope.rs` for the derived envelope. Versions in code match the
tables with their amendments (chrome-colour 2, glyph-area-coverage 2, ink-containment 2, the rest
1), pinned by a test. Only `tint-composition` maps. The arithmetic of sections 2 and 7 matched the
code where compared.

**Code and text disagree**

- `profile.rs` also names `trustsc.local/scenario-binding` and `trustsc.local/scenario-capture`
  version 1. The record defines neither.
- The rules are spread over a body that describes superseded versions and amendments at the end,
  including one placed under "Known limits". A reader can take section 2.3, 2.5, 2.6 or 7.1 as
  current.

**Open points**

| Point | Options |
|---|---|
| Does a change of applicability need a new version? Section 7.5 says it "changes which obligations exist or their outcome" and then requires a version for a changed composite count only; #93 and #106 changed applicability without one | (a) no, state that applicability is outside the identity and record it in verification files by obligation; (b) yes, version it |
| Known defects of version 1 predicates: #189 (`ink-in-bounds` counts a neighbour), #190 (coverage band from the box height), #191 (label colour against some faces) | (a) accept the record, which describes them, and fix each by a new version; (b) hold acceptance until fixed |
| The 4.5:1 contrast minimum is provisional (needs domain review) | (a) accept it as provisional; (b) obtain the review first |

**Risk of accepting as is.** Accepting the record of the arithmetic could be read as accepting the
arithmetic as adequate. It is not: #189 and #190 fail correct screens, `ink-in-bounds` passes an
empty node and `raw-image-digest` zero-fills outside the frame.

**Recommendation: amend first,** by recording the two scenario ids and settling the applicability
question. Then accept, with option (a) for the defects and wording that acceptance covers identity
and description, not adequacy.

## ADR-027: Bounded input, update order and critical-action policy

**Decides.** A closed platform event set and bounded queue, integer coordinate mapping, reverse
order hit testing with occlusion, press and release on the same target, bounded scalar editing, a
fixed update order, and a traced critical action that the host executes.

**Implemented.** `crates/trustsc/src/input.rs` (queue, resolver, latch, mapping, editing bounds);
`adapters/trustsc-vulkan-winit/src/lib.rs` (`InteractionState`, `run_windowed`, `deliver`, the
startup refusal of `TriggerHalt` without an input closure, `RequestStop`);
`verify_scenario.rs` for replay. Requirements REQ-TSC-INPUT-001 to 008 in the SDD, which records
that the windowed loop and real window events are not covered by automated tests.

**Code and text disagree**

- Section 8 said no committed screen declares `TriggerHalt`. `examples/endoscope_monitor` (#183)
  does, with a closure returning `Continue`. A dated amendment in the record now says so.
- The text event is "one Unicode scalar that the platform has already composed". The adapter takes
  the characters of winit's `logical_key`, not of `KeyEvent::text`, which winit documents as the
  field holding the produced text, dead-key cases included. `logical_key` ignores the Ctrl
  modifier, and the adapter reads no Ctrl state, so Ctrl+V would type `v`. Read from the code and
  winit 0.29.15's documentation; not tried on a keyboard.
- The doc comment of `resolve_press` still says the compiler lists every `Panel` first. Since #105
  it lists only top-level row backgrounds first. The record has the note; the code comment is stale.

**Not covered by the record**

- Touch: the adapter handles no `WindowEvent::Touch`. Where winit reports touch only that way, a
  touchscreen does nothing. Not tried.
- A `CriticalButton` has no pressed appearance (`renderer.rs`, `critical_button_chrome`). The
  record's section 5 speaks of `Button` only, so this is an omission rather than a contradiction.
- A window whose width and height ratios differ refuses all pointer input, reported on stderr
  only. With finding 4, no control, halt included, can then be operated at all. Section 9 row 5
  says keyboard input still works; the amendment states what that covers.
- A critical press suppressed by queue overflow is not on the audit trail (ADR-031 says so).

**Open points**

| Point | Options |
|---|---|
| Halt execution policy (section 8, "Open for domain review"): meaning, executor, audit of execution and failure, latency, orderly stop | (a) accept that the toolkit decides none of it and make each item an integrator obligation in the SDD and risk file; (b) specify part of it in the toolkit (for example an acknowledgement or a deadline), a new decision; (c) hold acceptance until a domain reviewer answers |
| Non-pointer operation of controls | (a) issue, accept meanwhile with the limit stated; (b) require it before acceptance |
| Refusing pointer input on an unsupported geometry | (a) keep, and require the device to fix the window; (b) letterbox (renderer work); (c) add a visible indication or an event to the host |
| Suppressed critical presses | (a) keep; (b) record them |
| Touch and modifier keys | (a) declare touch unsupported and ignore modified characters; (b) implement |

**Risk of accepting as is.** It would settle "the host executes the halt" while an application may
register a closure that ignores it (the only committed halt screen does), and while the control may
be unreachable without any operator-visible sign.

**Recommendation: amend first.** Record the answer to the halt question (option (a) is the one the
code supports) and state the keyboard, touch and geometry limits. The input mechanics themselves
are acceptable.

## ADR-028: Governed draw list and tessellated primitives

**Decides.** A dependency-free `no_std` draw list with caller storage and declared primitive costs,
CPU tessellation with own trigonometry, clip and opacity, and two solid lists in the renderer.

**Implemented.** `crates/trustsc-draw` (built for `thumbv7em-none-eabi` and tested in release in
CI), `crates/trustsc/src/draw_budget.rs`, `adapters/trustsc-vulkan-winit/src/draw_list.rs`,
`renderer.rs`, `primitive_pixel_tests.rs`. Costs, errors and the per-list check at renderer
construction match.

**Code and text disagree.** Nothing found. Two statements need reading with their limits:

- "A screen that cannot fit fails before its first frame" covers the solid lists only; text,
  images, traces and the waterfall have no declared cost.
- No production code uses the curved primitives, coverage or sampled quads, clip or opacity. Only
  panels, button faces, fields and the caret go through the list.

**Open points**

| Point | Options |
|---|---|
| HAZ-DRAW-004 (thin aliased strokes) is open with no issue | (a) leave to each component's admission; (b) file an issue now |
| A failed `add_*` ends the windowed run, not only the frame | (a) accept; (b) decide a degraded behaviour |
| The reference vectors (MduX#424) are still unpublished | accept TrustSC's own pin until they are |

**Risk of accepting as is.** Low. Much of the accepted surface is exercised by tests only.

**Recommendation: accept.**

## ADR-029: Nested containers, Column, Grid and Overlay

**Decides.** Three local-extension containers, four levels, a build-time integer solver, node order
as hit order with paint following it by layers, and `TRUSTSC-X008` for golden-referenced nodes.

**Implemented.** `crates/trustsc-ui-dsl-authoring` (`layout.rs`: `solve_container`,
`validate_no_overlap`; `safety.rs`; depth bound), `crates/trustsc/src/paint_layers.rs`,
`renderer.rs` (`record_layer`), `trustsc_ui_verify::uniform_ground`, `examples/container_layout`.
The pass table, layer rule, background order and annotation rules match.

**Code and text disagree**

- No contradiction found. The known limit of section 8 is understated: #189 shows `golden_bounds`
  also failing a control of an ordinary `Row`, not only an annotated container.
- No committed screen overlaps two non-panel nodes (the record says so), so layered painting rests
  on tests.

**Open points**

| Point | Options |
|---|---|
| Covering a critical control (finding 1) | (a) extend `TRUSTSC-X008` to every `CriticalButton`; (b) extend it to every node with a `requirement`; (c) require the annotation on critical buttons; (d) accept as the author's declared overlap and record the residual risk for critical controls by name |
| A container's `requirement` is not in the compiled package (section 6), so it is absent from verification reports | (a) accept source-only traceability; (b) change the package format |
| Rules stricter than the reference (section 7 rule 3, section 8) | (a) keep and propose upstream with MedUI#32; (b) relax |

**Risk of accepting as is.** A safety-relevant control without an annotation can be silently hidden
and made inoperable. The risk file states the residual for "other content" in general, not for
critical controls.

**Recommendation: amend first,** on the first open point. Option (a) is small and matches the intent
of section 8. The rest can be accepted.

## ADR-030: Script support and locale approval

**Decides.** Shaping stays on the host; four script tiers with closed feature lists; integer
positioning rules; evidence L1 to L8 for approving a locale; a closed list of what stays refused.
It leaves the choice of shaper open and recommends `harfrust`.

**Implemented.** Nothing new, as the record says. The existing behaviour it describes was checked
in part: `tools/trustsc-font-baker` refuses a declared `rtl` direction, applies the legacy `kern`
table only and rounds per advance; the committed Roboto face has `GDEF`, `GPOS` and `GSUB` and no
`kern`; the `trustsc` facade depends on `trustsc-text-authoring`; the two display recipes declare
no `[[charset]]`; HAZ-SCRIPT-001, 002, 004 and 007 are in the risk file. `rustybuzz` is archived
and `harfrust` 0.16.2 lists the dependencies named. Its comparison with HarfBuzz versions and with
MduX's shaper was not checked.

**Code and text disagree.** Nothing found. The "first follow-up" of decision 7 (closing X1, X3, X4
and X5) and the matrix of decision 8 have no issue.

**Open points**

| Point | Options |
|---|---|
| Does acceptance cover direction only? | (a) yes: decisions 1, 3 to 7 bind later work and claim nothing today; (b) wait for an implementation |
| Who writes the shaper (decision 2) | (a) reviewed crate (`harfrust`), with SOUP entries and a pinned-version assessment; (b) own implementation; (c) defer to the first Tier 2 or Tier 4 need. Tier 1 `GPOS` work will force the choice |
| Voiding approvals on any digest change (decision 5) | (a) keep; (b) per string, as MduX |
| The review sheets of #184 review strings, not the fixture corpus of L4 | a completed #184 review does not by itself satisfy L5; say so, or reword L5 |

**Risk of accepting as is.** Decision 4 re-bakes every package when applied, which would void
reviews collected before it. Meanwhile the refusals X1 and X3 to X5 are requirements not met.

**Recommendation: accept as direction only,** with that scope written into the status, the shaper
choice deferred explicitly (or taken), and an issue for the refusal gap. Do the position-rounding
change before commissioning reviews that must survive it.

## ADR-031: Audit trail ownership, export and bounds

**Decides.** The toolkit records and the host persists through a sink called once per event; the
in-memory trail is bounded, drops the newest event and counts it.

**Implemented.** `crates/trustsc-governance/src/lib.rs` (`MemoryAuditSink`,
`DEFAULT_AUDIT_CAPACITY`, export and summary counters), `App::with_audit_sink` and `AuditRecorder`
in the windowed adapter, with tests.

**Code and text disagree.** Nothing found. The sink belongs to the adapter's `App`: another adapter
or a direct `Framework` user must write the same delivery. Scenario replay records no audit event.

**Open points**

| Point | Options |
|---|---|
| Events have no timestamp | (a) leave to the host, as written; (b) add an injected time |
| The sink returns nothing | (a) keep; (b) return a result so the toolkit can report a failed write |
| A critical application may run without a sink | (a) keep; (b) refuse a screen with a critical control and no sink, as for a halt without a closure |

**Risk of accepting as is.** A halt may leave no persisted trace in an application that registers
no sink; only stderr says so.

**Recommendation: accept.** The open points are policy choices the record states; option (b) of the
third can be a later amendment.

## Follow-up work to file once decided

Not filed here, since several depend on the decisions: the untracked inventory gaps (ADR-025); the
two unrecorded profile ids (ADR-026); keyboard activation, touch, modifier and composed text, stale
`resolve_press` comment, halt obligations (ADR-027); cover of critical controls (ADR-029); the
refusal gap X1 and X3 to X5, the locale matrix (ADR-030); widening #188 to the other node kinds.
