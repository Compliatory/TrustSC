# IEC 60601-1-8:2006 — Alarm systems in medical electrical equipment and systems

> **Clause mapping not verified against an authorised copy** (details
> [below](#clause-mapping-not-verified)).

This folder is the alarm-systems part of TrustSC's regulatory reference corpus
([ADR-019](../adr/ADR-019-regulatory-standards-reference-corpus.md), amendment of 2026-12-04):
original prose written against clause numbers and titles, with no normative text reproduced or
paraphrased. It exists so that an alarm-related requirement, hazard record or component proposal has
a clause key to cite. It documents design intent only and establishes no conformity claim. TrustSC
has no alarm system, and nothing here says that any TrustSC component satisfies a clause.

## Citation key

`IEC 60601-1-8:2006 §<clause> <Short clause title>`, for example
`IEC 60601-1-8:2006 §6.8 Alarm signal inactivation states`.

The key stands for the 2006 edition **as amended** by Amendment 1 (2012) and Amendment 2 (2020).
The amendments are not part of the key: the shared format is `<Standard>:<year> §<clause>`, which has
no place for an amendment suffix, and an amendment year is not an edition year. This matches how
`IEC 62304:2006` is cited although it was amended. `trustsc-docs-lint` refuses other spellings.
MduX uses the same key.

## Clause mapping not verified

TrustSC's authors of this corpus had no authorised copy of the standard.

- Clause numbers and titles are taken from MduX's `docs/iec60601-1-8/AI-Reference.json` at commit
  `83eab2d9e6e5626419f651c582b08140284b519b`.
- MduX records that it checked those numbers and headings against the table of contents in a publicly
  available preview of the consolidated edition, and no requirement text. TrustSC has not repeated
  that check.
- Statements about what a clause concerns are inferences from its title.
- Sub-clauses deeper than those listed, and the annexes, are not cited.

This notice stays until a reviewer with access to the standard confirms the mapping, with the
review recorded here.

## Modules

| Module | Clauses | Focus |
|---|---|---|
| [01-scope-and-terms.md](01-scope-and-terms.md) | §1-§3 | Scope, references, terms; relationship to usability and risk processes |
| [02-general-requirements-and-documents.md](02-general-requirements-and-documents.md) | §4-§5 | General requirements; identification, marking and documents |
| [03-alarm-systems.md](03-alarm-systems.md) | §6 | Alarm systems, one section per sub-clause |

## What stays with the integrator

Alarm-condition detection, priority assignment, auditory signals, limits, presets, logging,
distribution and the alarm system's risk analysis. TrustSC offers on-screen status text and colour
(`StatusIndicator`), delivery of a press to the host (`Button`, `CriticalButton`) and a provisional
text contrast check; whether and how a device uses them in an alarm system is the manufacturer's
decision and verification.

## Other resources

- [`AI-Reference.md`](AI-Reference.md) — one row per clause.
- [`../governance/citation-convention.md`](../governance/citation-convention.md) — citation format
  and the `Justification` object.
- No JSON Schema is specific to this folder: TrustSC has no alarm governance type to align one with.
