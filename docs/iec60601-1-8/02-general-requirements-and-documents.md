# IEC 60601-1-8: General requirements, identification, marking and documents

> **Clause mapping not verified against an authorised copy.** The clause numbers and titles in this
> module have not been checked by TrustSC against an authorised copy of the standard, and no clause
> text was read. Where this page says what a clause is about, that is an inference from its title.
> Check every key against your own licensed copy before using it in a submission or a
> `Justification` object. See [`README.md`](README.md#clause-mapping-not-verified).

## Module overview

Clauses 4 and 5. These are mostly obligations on a device and its manufacturer.

---

## IEC 60601-1-8:2006 §4 General requirements

The title announces requirements that apply across the alarm system. For a device built on
TrustSC they are the integrator's: the alarm system's risk analysis, the choice of risk controls and
the evidence that they work. `trustsc-governance` offers `Requirement`, `Hazard`, verification and
audit types in which an application can record some of that; it performs none of the analysis.

## IEC 60601-1-8:2006 §5 ME equipment identification, marking and documents

The title concerns how the equipment is identified, marked and documented. TrustSC is not
equipment and ships no device labelling.

## IEC 60601-1-8:2006 §5.1 Indicator lights and controls

Indicator lights and physical controls are hardware, outside a UI SDK. Whether anything under
this title also bears on on-screen elements such as `StatusIndicator` or `CriticalButton` has to be
read from the standard itself; this page does not assume either answer.

## IEC 60601-1-8:2006 §5.2 Accompanying documents

The accompanying documents describe one device's behaviour. The user manual that
`trustsc-manual-gen` generates is built from screen captures and prose an application supplies; it
contains alarm information only if the manufacturer writes it, and it is not checked for it.
