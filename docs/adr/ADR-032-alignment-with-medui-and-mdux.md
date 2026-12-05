# ADR-032: Alignment with MedUI and MduX

## Status

Accepted: decided by the maintainer on 2026-12-05.

This record states which source prevails. It does not by itself close any recorded divergence, and
it makes no certification or conformance claim.

## Context

Rust is not yet established in medical devices, so confidence in TrustSC has to come from its
interoperability with MduX, its C++ sibling: what is used with MduX (tools, inputs, MedUI sources,
recipes, evidence) must be usable with TrustSC. Both pin the MedUI contract. The
[interoperability audit](../parity/interoperability-audit.md) of 2026-12-05 found that they share
the language contract and little else, and left open for each difference which side should change.

## Decision

1. **MedUI is authoritative.** Where the shared contract defines a behaviour, both projects follow
   it, whatever either does today.
2. **Where MedUI is silent, MduX is the reference.** TrustSC follows MduX's behaviour, format or
   value.
3. **A defect of MduX is fixed in MduX, not reproduced.** TrustSC does not copy it to look aligned.
   The difference stays recorded until MduX is fixed.

The rule applies before a change is made: a new rule, extension, stricter refusal, format or API is
checked against MedUI and MduX first, and is preferably settled in MedUI or on both sides rather
than in TrustSC alone.

## Flagging a new divergence

A change that creates, alters or closes a divergence says so in its pull request and updates the
record in that same pull request.

- Where a probe of the interoperability comparison observes it: run
  [`scripts/interop/run.py`](../../scripts/interop/run.py) with `--update` and commit
  [`expected.json`](../../scripts/interop/expected.json). A new or changed result that is not
  visibly an agreement gets `"issues": null`, which fails CI until replaced by the numbers of the
  TrustSC issues that track the divergence, or by `[]` where the two projects agree. A divergence
  that is MduX's to fix points at the epic
  [#227](https://github.com/Compliatory/TrustSC/issues/227) and names its upstream issue or
  [draft](../parity/upstream-drafts.md) in `note`.
- Where no probe observes it (rendering, input and evidence today): record it in the
  [audit](../parity/interoperability-audit.md), with a TrustSC issue.

The CI job compares only what its probes cover, so a green job does not show that a change creates
no divergence.

## Consequences

- A recorded divergence is a task with an owner (MedUI, MduX or TrustSC), not an accepted state.
- Following MduX where MedUI is silent can change what TrustSC accepts or renders; each such change
  is reviewed with its evidence, and no check or threshold of TrustSC is lowered by this record. A
  conflict between an MduX behaviour and such a check is reported to the maintainer.
- Changes in other repositories follow their own process.

## References

- [Interoperability audit](../parity/interoperability-audit.md), epic
  [#227](https://github.com/Compliatory/TrustSC/issues/227)
- ADR-023 (themes and token families), ADR-025 (local extensions)
