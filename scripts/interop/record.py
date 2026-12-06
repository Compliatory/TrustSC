"""The committed record (expected.json) and its comparison with an observed run.

A record is `{section: {probe: {"issues": [...], "result": ...}}}`. `issues` names the TrustSC
issues that track the divergence the result shows; `[]` says the two projects agree there. `null`
is what `--update` writes for a result nobody has classified yet, and never passes.
"""

import json


# What a scenario can say about input, by family: the directive of MduX's format that names it and
# the event kinds of TrustSC's schema that do.
SCENARIO_FAMILIES = {"pointer": ("pointer", ("PointerDown", "PointerUp", "PointerMove")),
                     "key": ("key", ("KeyDown", "KeyUp")),
                     "text": ("text", ("CharTyped", "TextCommitted")),
                     "focus": ("focus", ("FocusChanged",))}


def scenario_families(result):
    """The families each format supports: {"mdux": [...], "trustsc": [...]}."""
    baked = [d.split()[0] for d, v in result["mdux"].items() if v == "baked"]
    kinds = result["trustsc"]["event kinds"]
    return {side: [f for f, (directive, events) in SCENARIO_FAMILIES.items() if present(directive, events)]
            for side, present in (("mdux", lambda d, e: d in baked),
                                  ("trustsc", lambda d, e: any(k in kinds for k in e)))}


def diverges(section, probe, result, results):
    """True or False where the result itself says whether the projects differ, else None."""
    if section == "medui":
        return result["mdux"] != result["trustsc"]
    if section == "cli" and "mdux" in result:
        return result["mdux"] != result["trustsc"]
    if section == "reference":
        if probe == "rectangles":
            return bool(result["differing"])
        if probe in ("node order", "golden references"):
            return result["mdux"] != result["trustsc"]
    if section == "rendered":
        return result["mdux"] != result["trustsc"]
    if section == "evidence":
        if probe == "envelope rows":
            return result["mdux"]["rows"] != result["trustsc"]["rows"]
        return result["mdux"] != result["trustsc"]
    if section == "input":
        if probe.startswith("pointer press at the pixel"):
            # The control is named by the probe: `... resolves for <node>`.
            return result["trustsc"].split()[-1] != probe.rsplit(" ", 1)[1]
        if probe == "keyboard operation of buttons":
            has = any(result["mdux"].values())
            return None if has else bool(result["trustsc"]["focus order"])
        if probe == "scenario input directives":
            families = scenario_families(result)
            return families["mdux"] != families["trustsc"]
    if section == "layout":
        return bool(result.get("differing rectangles", True)) or not result.get("same order")
    if section == "contract":
        if probe.startswith("differing "):
            return bool(result)
        if probe == "theme RGBA":
            return any(v["mdux"] != v["trustsc"] for v in result.values())
        if probe.endswith("committed grammar matches the tool"):
            return not result
    if section == "compiled":
        # mdux-meduic compiled the construct; trustsc-medui-check judged the same probe source.
        ours = results.get("medui", {}).get(f"probe/{probe}")
        if ours and (result["exit"] == 0) != (ours["trustsc"]["exit"] == 0):
            return True
    return None


def _tracking(issues):
    if issues is None:
        return "not classified"
    return "tracked by " + ", ".join(f"#{n}" for n in issues) if issues else "recorded as agreeing"


def _show(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=False)


def _results(record):
    return {s: {p: e["result"] for p, e in probes.items()} for s, probes in record.items()}


def annotation_problems(record):
    """Entries of the record that do not say, consistently, what they diverge on."""
    problems = []
    results = _results(record)
    for section, probes in sorted(record.items()):
        for probe, entry in sorted(probes.items()):
            name = f"{section} / {probe}"
            issues = entry.get("issues")
            if not (isinstance(issues, list) and all(type(n) is int and n > 0 for n in issues)):
                problems.append(f"{name}: 'issues' must be a list of issue numbers ([] if the "
                                f"projects agree), found {_show(issues)}")
                continue
            differ = diverges(section, probe, entry["result"], results)
            if differ is True and not issues:
                problems.append(f"{name}: the result shows a divergence but names no tracking issue")
            if differ is False and issues:
                problems.append(f"{name}: the result shows agreement but is {_tracking(issues)}")
    return problems


def compare(record, observed):
    """One readable message per difference between the record and an observed run."""
    messages = []
    if not record:
        return ["the record is empty: nothing would be compared"]
    for section in sorted(set(record) | set(observed)):
        recorded, seen = record.get(section, {}), observed.get(section, {})
        if not seen:
            messages.append(f"{section}: no probe of this section ran")
            continue
        for probe in sorted(set(recorded) | set(seen)):
            name = f"{section} / {probe}"
            if probe not in seen:
                messages.append(f"PROBE DID NOT RUN  {name} "
                                f"({_tracking(recorded[probe].get('issues'))})")
                continue
            now = seen[probe]
            differ = diverges(section, probe, now, observed)
            if probe not in recorded:
                kind = "NEW DIVERGENCE" if differ else "UNRECORDED PROBE"
                messages.append(f"{kind}  {name} (no tracking issue yet)\n    observed: {_show(now)}")
                continue
            before, issues = recorded[probe]["result"], recorded[probe].get("issues")
            # Compared as JSON text, so that true, 1 and 1.0 stay different.
            if _show(before) == _show(now):
                continue
            if issues and differ is False:
                kind = "CLOSED DIVERGENCE"
            elif issues == [] and differ is not False:
                kind = "NEW DIVERGENCE"
            else:
                kind = "CHANGED RESULT"
            messages.append(f"{kind}  {name} ({_tracking(issues)})\n"
                            f"    recorded: {_show(before)}\n    observed: {_show(now)}")
    return messages


def updated(record, observed):
    """The observed results as a record. Only an unchanged result keeps its classification."""
    new = {}
    for section, probes in observed.items():
        new[section] = {}
        for probe, result in probes.items():
            old = record.get(section, {}).get(probe)
            if old and _show(old["result"]) == _show(result):
                new[section][probe] = old
            else:
                agrees = diverges(section, probe, result, observed) is False
                new[section][probe] = {"issues": [] if agrees else None, "result": result}
    return new


def dumps(record):
    return json.dumps(record, indent=1, sort_keys=True, ensure_ascii=False) + "\n"
