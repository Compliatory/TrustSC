*A compact index over `docs/iec60601-1-8/`, one row per clause. It contains no reproduced standard
text (see [`../governance/citation-convention.md`](../governance/citation-convention.md)).*

# IEC 60601-1-8:2006 — AI-Reference index

> **Clause mapping not verified against an authorised copy.** See
> [`README.md`](README.md#clause-mapping-not-verified) before citing any key below. No row claims
> that TrustSC satisfies a clause.

| Clause | Pointer | Module |
|---|---|---|
| `IEC 60601-1-8:2006 §1 Scope, object and related standards` | Decide first whether the device has an alarm system at all; a UI toolkit cannot decide it. | [01-scope-and-terms.md](01-scope-and-terms.md#iec-60601-1-82006-1-scope-object-and-related-standards) |
| `IEC 60601-1-8:2006 §2 Normative references` | Identify the referenced documents from your licensed copy; this corpus does not list them. | [01-scope-and-terms.md](01-scope-and-terms.md#iec-60601-1-82006-2-normative-references) |
| `IEC 60601-1-8:2006 §3 Terms and definitions` | Take definitions from the standard; TrustSC names such as `Alert` are not defined terms. | [01-scope-and-terms.md](01-scope-and-terms.md#iec-60601-1-82006-3-terms-and-definitions) |
| — Relationship to IEC 62366-1 and ISO 14971 | Not a clause: alarm design also sits in the usability and risk processes. | [01-scope-and-terms.md](01-scope-and-terms.md#relationship-to-iec-62366-1-and-iso-14971) |
| `IEC 60601-1-8:2006 §4 General requirements` | Alarm design belongs inside the manufacturer's risk and usability processes. | [02-general-requirements-and-documents.md](02-general-requirements-and-documents.md#iec-60601-1-82006-4-general-requirements) |
| `IEC 60601-1-8:2006 §5 ME equipment identification, marking and documents` | Marking and documents describe a device, so the manufacturer writes them. | [02-general-requirements-and-documents.md](02-general-requirements-and-documents.md#iec-60601-1-82006-5-me-equipment-identification-marking-and-documents) |
| `IEC 60601-1-8:2006 §5.1 Indicator lights and controls` | Physical lights and controls are device hardware; relevance to on-screen elements is the integrator's call. | [02-general-requirements-and-documents.md](02-general-requirements-and-documents.md#iec-60601-1-82006-51-indicator-lights-and-controls) |
| `IEC 60601-1-8:2006 §5.2 Accompanying documents` | The manufacturer documents the device's alarm behaviour. | [02-general-requirements-and-documents.md](02-general-requirements-and-documents.md#iec-60601-1-82006-52-accompanying-documents) |
| `IEC 60601-1-8:2006 §6.1 Alarm condition` | Detecting a condition and assigning its priority are the integrator's; `StatusIndicator` has no priority. | [03-alarm-systems.md](03-alarm-systems.md#iec-60601-1-82006-61-alarm-condition) |
| `IEC 60601-1-8:2006 §6.2 Disclosures for intelligent alarm system` | Any such logic and its disclosure belong to the device. | [03-alarm-systems.md](03-alarm-systems.md#iec-60601-1-82006-62-disclosures-for-intelligent-alarm-system) |
| `IEC 60601-1-8:2006 §6.3 Generation of alarm signals` | Colours and text labels can be drawn; auditory signals, flashing, priority coding and signal timing are not provided. | [03-alarm-systems.md](03-alarm-systems.md#iec-60601-1-82006-63-generation-of-alarm-signals) |
| `IEC 60601-1-8:2006 §6.4 Disclosure of delays` | Delays span the whole device pipeline, so the manufacturer measures and discloses them. | [03-alarm-systems.md](03-alarm-systems.md#iec-60601-1-82006-64-disclosure-of-delays) |
| `IEC 60601-1-8:2006 §6.5 Alarm presets` | Preset storage, selection and defaults are not provided. | [03-alarm-systems.md](03-alarm-systems.md#iec-60601-1-82006-65-alarm-presets) |
| `IEC 60601-1-8:2006 §6.6 Alarm limit` | No limit model or limit editor is provided; values and defaults are the manufacturer's. | [03-alarm-systems.md](03-alarm-systems.md#iec-60601-1-82006-66-alarm-limit) |
| `IEC 60601-1-8:2006 §6.7 Alarm system security` | Access to alarm settings is the device's to control. | [03-alarm-systems.md](03-alarm-systems.md#iec-60601-1-82006-67-alarm-system-security) |
| `IEC 60601-1-8:2006 §6.8 Alarm signal inactivation states` | A press can reach the host; no inactivation state, timer or indication is provided. | [03-alarm-systems.md](03-alarm-systems.md#iec-60601-1-82006-68-alarm-signal-inactivation-states) |
| `IEC 60601-1-8:2006 §6.9 Alarm reset` | Reset behaviour is not provided. | [03-alarm-systems.md](03-alarm-systems.md#iec-60601-1-82006-69-alarm-reset) |
| `IEC 60601-1-8:2006 §6.10 Non-latching and latching alarm signals` | Latching is device state; the toolkit draws the state the application selects. | [03-alarm-systems.md](03-alarm-systems.md#iec-60601-1-82006-610-non-latching-and-latching-alarm-signals) |
| `IEC 60601-1-8:2006 §6.11 Distributed alarm system and distributed information systems about alarm conditions` | Remote alarm delivery is not provided. | [03-alarm-systems.md](03-alarm-systems.md#iec-60601-1-82006-611-distributed-alarm-system-and-distributed-information-systems-about-alarm-conditions) |
| `IEC 60601-1-8:2006 §6.12 Alarm condition system logging` | No alarm log is provided; in-memory audit events are not one. | [03-alarm-systems.md](03-alarm-systems.md#iec-60601-1-82006-612-alarm-condition-system-logging) |
| `IEC 60601-1-8:2006 §6.13 Alarm system functions` | The functions of the alarm system as a whole are the integrator's to design and verify. | [03-alarm-systems.md](03-alarm-systems.md#iec-60601-1-82006-613-alarm-system-functions) |
