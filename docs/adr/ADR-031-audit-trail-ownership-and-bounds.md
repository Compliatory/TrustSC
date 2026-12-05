# ADR-031: Audit trail ownership, export and bounds

## Status

Accepted (2026-12-05, maintainer decision, #185), following the
[review](../governance/proposed-adr-review-025-031.md). Implemented by
[#171](https://github.com/Compliatory/TrustSC/issues/171).

The record is accepted as written: events carry no timestamp, the sink returns nothing, and a screen
with a critical control may run without a sink, in which case a halt leaves no persisted trace.
Refusing such a screen may be a later amendment; it is not decided. The sink belongs to the windowed
adapter's `App`: another adapter, or a direct `Framework` user, has to write the same delivery.
Scenario replay records no audit event.

It completes [ADR-027](ADR-027-bounded-input-and-critical-action.md) §8, which left open how the
audit events of a run are persisted.

## Context

The windowed adapter printed `audit_export()` once, before the event loop. Events recorded later,
critical activations among them, stayed in an unbounded in-memory list that the application could
not reach, since `App::run` consumes the framework. They were lost when the process stopped.

## Decision

### 1. The toolkit records, the host persists

As for a critical action, which the toolkit traces and the host executes, TrustSC records audit
events and hands them over. It writes no file and opens no connection: the storage medium, its
integrity and its retention are properties of the device that the toolkit does not know.

### 2. A sink, called once per event

`App::with_audit_sink(FnMut(&AuditEvent))` registers the host's sink. `run` calls it for every
event of the framework's trail, in sequence order: first those recorded before the run (before
any of its startup refusals), then each
one synchronously as it is recorded. A critical activation reaches the sink before its widget event
reaches the input closure.

There is therefore no export step at the end of a run, and nothing for a window close, a requested
stop, an automatic close or a rendering error to skip. An export on exit alone was rejected: a power
cut, an abort or a kill would lose the whole run.

The sink returns nothing. A host that cannot persist an event knows it and the toolkit could not
act on it: what the device does then is the host's policy. Sequence numbers are consecutive, so a
reader of the persisted records can detect a missing one inside the series, though not a missing
tail.

### 3. A bounded trail that drops the newest event and counts it

The in-memory trail retains `DEFAULT_AUDIT_CAPACITY` (4096) events;
`ComplianceProgram::set_audit_capacity` changes that before the program is handed to the builder.
The bound counts events, not bytes. When the trail is full:

- the **newest** event is not retained, as in the input queues of ADR-027 §2; the retained trail
  stays an unbroken record from its start;
- it still consumes a sequence number, and a saturating counter counts it
  (`dropped_audit_events()`);
- `audit_export()` ends with `dropped_audit_events=<n>` and the release summary carries
  `audit_events_dropped=<n>`, both only when something was dropped;
- a registered sink **still receives it**: the bound limits retention, not delivery.

The adapter reports on stderr events dropped before the run (`audit_events_dropped_before_run`),
which no sink can receive any more. Without a sink it reports an event the full trail did not keep
(`audit_event_lost`) and, when the run ends or is refused, how many events nothing received or
printed (`audit_events_not_exported`).

### 4. A sink is optional

An application without a critical control, a demonstrator for instance, needs no storage, so no
sink is required and no screen is refused for lacking one. The report of §3 is on stderr only; a
device that must keep the trail registers a sink, and verifying that is the integrator's.

## Consequences

- The trail was unbounded; an application recording more than 4096 events and reading only
  `audit_export()` now loses the later ones, visibly.
- The sink runs on the event loop thread. A slow one delays frames, and one that panics ends the
  run.
- Recording formats and copies strings on the heap, as before; this path is not claimed to be
  allocation-free.

## What stays with the integrator

Durable storage and flushing, detection and handling of a failed write, integrity and
authenticity of the records, access control, retention, and **timestamps**: an `AuditEvent` has a
sequence number, a category and a message, no time. An abrupt stop between the recording of an
event and the end of the sink loses that event. An activation that the toolkit suppresses, after an
input queue overflow for instance, records no audit event.

```json
{
  "justification_id": "JUS-019",
  "standard": "IEC 62304",
  "clause_ref": "IEC 62304:2006 §5.4.2 Develop a detailed design for interfaces",
  "rationale": "The interface for audit events between the toolkit and the device software is a synchronous call per recorded event, with a bounded, loss-counting trail behind it. The integrator can place storage in its own software items and verify it, and a loss inside the toolkit is observable.",
  "evidence_refs": [
    "docs/adr/ADR-031-audit-trail-ownership-and-bounds.md",
    "crates/trustsc-governance/src/lib.rs",
    "adapters/trustsc-vulkan-winit/src/lib.rs"
  ]
}
```
