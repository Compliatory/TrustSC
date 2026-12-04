# IEC 60601-1-8: Scope, normative references, terms

> **Clause mapping not verified against an authorised copy.** The clause numbers and titles in this
> module have not been checked by TrustSC against an authorised copy of the standard, and no clause
> text was read. Where this page says what a clause is about, that is an inference from its title.
> Check every key against your own licensed copy before using it in a submission or a
> `Justification` object. See [`README.md`](README.md#clause-mapping-not-verified).

## Module overview

Clauses 1 to 3. Nothing here restates the standard; each section says what the integrator does
with the clause and where TrustSC stops.

---

## IEC 60601-1-8:2006 §1 Scope, object and related standards

The title announces where the standard sets its boundary and how it sits beside other documents.
Whether a product falls inside that boundary is a question about the product, so the manufacturer
answers it.

TrustSC is a UI SDK. The part of an alarm chain it can touch is what appears on a screen and how an
operator's press reaches the application. It detects no alarm condition and produces no sound.

## IEC 60601-1-8:2006 §2 Normative references

This corpus does not list the referenced documents, because it has not read them from the
standard. The manufacturer takes that list from a licensed copy and decides which entries apply.
TrustSC has no mechanism attached to this clause.

## IEC 60601-1-8:2006 §3 Terms and definitions

No definition is restated here. Names in TrustSC must not be read as the standard's terms: the
`Alert` colour token and the `STR-NS-ALERT` state label of `examples/class_c_monitor` are choices of
this repository, with no claim that they match any defined term or priority.

## Relationship to IEC 62366-1 and ISO 14971

This heading is not a clause of IEC 60601-1-8 and has no citation key. Alarm presentation is also a
usability engineering subject ([`../iec62366/`](../iec62366/README.md)), and an alarm signal is
commonly relied on as a risk control inside risk management ([`../iso14971/`](../iso14971/README.md)).
Both processes are the manufacturer's to run for the device.
