# IEC 60601-1-8: Alarm systems

> **Clause mapping not verified against an authorised copy.** The clause numbers and titles in this
> module have not been checked by TrustSC against an authorised copy of the standard, and no clause
> text was read. Where this page says what a clause is about, that is an inference from its title.
> Check every key against your own licensed copy before using it in a submission or a
> `Justification` object. See [`README.md`](README.md#clause-mapping-not-verified).

## Module overview

Clause 6 and its thirteen sub-clauses. The clause itself has no section of its own here; cite a
sub-clause.

| Subject | Where it stands |
|---|---|
| On-screen status text and colour | `StatusIndicator`, meaning assigned by the application |
| Operator press delivery | `Button`, `CriticalButton`, executed by the host |
| Text contrast measurement | `text_contrast`, provisional WCAG 2 ratio, not derived from this standard |
| Alarm-condition detection and priority assignment | Integrator |
| Auditory signals, flashing, limits, presets, logging, distribution | Not provided |
| The alarm system's risk analysis | Integrator |

None of these entries claims that a TrustSC component satisfies a clause.

---

## IEC 60601-1-8:2006 §6.1 Alarm condition

Deciding that a condition exists, and how urgent it is, is device logic and clinical risk
analysis. TrustSC has no alarm-condition type and no priority attribute. In `class_c_monitor` the
application code picks the state of `system-status` with `set_status`; the toolkit does not know why.

## IEC 60601-1-8:2006 §6.2 Disclosures for intelligent alarm system

TrustSC provides no alarm decision logic of this kind. The ML inference example in
`class_c_monitor` is a demonstration, not an intelligent alarm system, and this corpus claims nothing
about it under this title.

## IEC 60601-1-8:2006 §6.3 Generation of alarm signals

For the visual side, TrustSC provides parts a designer might use:

- `StatusIndicator` shows one of a closed list of approved text states, selected by the application
  by index, each with a theme colour token chosen in the `.medui` source (the neutral token when
  `colors` is omitted). The toolkit gives a state no meaning, priority or flashing behaviour, and
  does not check that states differ in colour.
- The `text_contrast` check of `--verify-ui` measures the drawn pixels of text nodes, including
  `StatusIndicator`, against a 4.5:1 ratio that is provisional and taken from WCAG 2
  ([operator guide](../verification/ui-verification.md)). That threshold is not derived from this
  standard, and the check says nothing about viewing distance, viewing angle, ambient light or
  whether an operator notices a signal.

Auditory alarm signals are not provided: TrustSC has no audio path. Which priority a condition has,
how each priority looks and sounds, and the evidence that people perceive it are the integrator's.

## IEC 60601-1-8:2006 §6.4 Disclosure of delays

A delay runs from the physical event to the signal an operator receives, through sensing,
processing and output. TrustSC covers only a part of the output end and provides no figure to
disclose.

## IEC 60601-1-8:2006 §6.5 Alarm presets

TrustSC stores no alarm settings. Presets, their defaults and who may select them are the
device's.

## IEC 60601-1-8:2006 §6.6 Alarm limit

TrustSC has no alarm-limit type and no limit editor. A `NumericDisplay` shows a value the
application supplies and compares it with nothing.

## IEC 60601-1-8:2006 §6.7 Alarm system security

TrustSC has no user, role or access-control mechanism. The wider security process is covered by
[`../iec81001/`](../iec81001/README.md), which does not replace this clause.

## IEC 60601-1-8:2006 §6.8 Alarm signal inactivation states

A `Button` press reaches the application as `ButtonPressed`, and a `CriticalButton` press as
`CriticalAction` with a trace ([ADR-027](../adr/ADR-027-bounded-input-and-critical-action.md)); the
toolkit executes neither. An application could use such an event as an operator's request to pause or
silence a signal. The toolkit has no inactivation state, no duration, no indication of its own and no
event that means "acknowledge" or "pause". The audit events recorded for critical actions are held in
memory only.

## IEC 60601-1-8:2006 §6.9 Alarm reset

TrustSC defines no reset action. A control that requests one is an application design, delivered
by the same press events as any other button, and its effect is the device's.

## IEC 60601-1-8:2006 §6.10 Non-latching and latching alarm signals

Whether a signal persists after its condition ends is device state. `StatusIndicator` draws the
index the application last supplied and infers nothing from the history.

## IEC 60601-1-8:2006 §6.11 Distributed alarm system and distributed information systems about alarm conditions

TrustSC has no network stack. Delivering alarm information to other equipment, and handling the
loss of that path, belong to the device and system design.

## IEC 60601-1-8:2006 §6.12 Alarm condition system logging

TrustSC keeps no log of alarm conditions. The `trustsc-governance` audit trail and the
critical-action audit events are held in memory, with no persistence after startup, and must not be
presented as an alarm log.

## IEC 60601-1-8:2006 §6.13 Alarm system functions

The title is broad, and this page does not guess its content. The integrator designs, verifies
and risk-analyses the alarm system as a whole; TrustSC supplies no alarm system.
