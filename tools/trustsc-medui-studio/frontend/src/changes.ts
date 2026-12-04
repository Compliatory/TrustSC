// Pure document diffing for the wave-S14 guard rails: what changed in the in-memory AST versus
// the loaded file, which of those changes touch golden-reference evidence (safety-critical
// nodes, and any positioned node — those get automatic golden Bounds references per ADR-014),
// and therefore whether the "CI re-approval required" banner must show. Wave S15 reuses the same
// entries as the proposal summary.

import type { ContainerItemDto, NodeDefinitionDto, ScreenDefinitionDto } from "./api.js";
import { isContainer, walkItems } from "./ast.js";

export interface ChangeEntry {
  id: string;
  change: "added" | "removed" | "modified";
  /** position / width / height (nodes) or height / spacing (rows) changed. */
  geometryChanged: boolean;
  /** The node carries (or carried) a `@safety_critical` annotation. */
  safetyCritical: boolean;
  /** The change touches golden-reference evidence: geometry of a safety-critical *or* positioned
   * node changed, a golden-bearing node was added/removed, or the annotation itself changed. */
  goldenAffected: boolean;
}

export interface ScreenDiff {
  entries: ChangeEntry[];
  /** Screen-level layout (kind/spacing/padding) or declared surface changed. */
  screenChanged: boolean;
}

interface Snapshot {
  nodes: Map<string, NodeDefinitionDto>;
  containers: Map<string, ContainerItemDto>;
}

function snapshot(screen: ScreenDefinitionDto): Snapshot {
  const nodes = new Map<string, NodeDefinitionDto>();
  const containers = new Map<string, ContainerItemDto>();
  for (const item of walkItems(screen)) {
    if (isContainer(item)) {
      containers.set(item.id, item);
    } else {
      nodes.set(item.id, item);
    }
  }
  return { nodes, containers };
}

/** Structural equality via JSON. Sound here because both sides share construction lineage: the
 * "before" objects come from one server parse and every edit spreads them field-for-field, so key
 * order never diverges between the two versions being compared. */
function same(a: unknown, b: unknown): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

function nodeHasGoldenEvidence(node: NodeDefinitionDto): boolean {
  return node.safety_critical !== null || node.position !== null;
}

function nodeEntry(id: string, before: NodeDefinitionDto | undefined, after: NodeDefinitionDto | undefined): ChangeEntry | null {
  if (before && !after) {
    return {
      id,
      change: "removed",
      geometryChanged: false,
      safetyCritical: before.safety_critical !== null,
      goldenAffected: nodeHasGoldenEvidence(before),
    };
  }
  if (!before && after) {
    return {
      id,
      change: "added",
      geometryChanged: false,
      safetyCritical: after.safety_critical !== null,
      goldenAffected: nodeHasGoldenEvidence(after),
    };
  }
  if (!before || !after || same(before, after)) {
    return null;
  }
  const geometryChanged =
    !same(before.position, after.position) || !same(before.width, after.width) || !same(before.height, after.height);
  const annotationChanged = !same(before.safety_critical, after.safety_critical);
  const safetyCritical = before.safety_critical !== null || after.safety_critical !== null;
  return {
    id,
    change: "modified",
    geometryChanged,
    safetyCritical,
    goldenAffected:
      annotationChanged || (geometryChanged && (safetyCritical || before.position !== null || after.position !== null)),
  };
}

/** Whether the screen holds an annotated item that the solver places, and so can move. */
function hasFlowGolden(side: Snapshot): boolean {
  return (
    [...side.nodes.values()].some((node) => node.safety_critical !== null && node.position === null) ||
    [...side.containers.values()].some((container) => container.type !== "Row" && !!container.safety_critical)
  );
}

/** Whether the screen holds any golden evidence, positioned nodes included. */
function hasAnyGolden(side: Snapshot): boolean {
  return hasFlowGolden(side) || [...side.nodes.values()].some(nodeHasGoldenEvidence);
}

function containerEntry(
  id: string,
  before: ContainerItemDto | undefined,
  after: ContainerItemDto | undefined,
  flowGolden: boolean,
  anyGolden: boolean,
): ChangeEntry | null {
  const annotated = (container: ContainerItemDto | undefined): boolean =>
    !!container && container.type !== "Row" && !!container.safety_critical;
  const safetyCritical = annotated(before) || annotated(after);
  if (!before || !after) {
    const change = before ? "removed" : "added";
    // Adding or removing a container can move any annotated item the solver places.
    return { id, change, geometryChanged: false, safetyCritical, goldenAffected: safetyCritical || flowGolden };
  }
  // Children are diffed on their own; only the container's own fields matter here.
  const ownBefore = { ...before, children: [] };
  const ownAfter = { ...after, children: [] };
  if (same(ownBefore, ownAfter)) {
    return null;
  }
  const geometry = (container: ContainerItemDto): unknown[] =>
    container.type === "Row"
      ? [container.height, container.spacing]
      : [
          container.width,
          container.height,
          container.spacing,
          container.columns,
          container.align,
          container.distribute,
          container.valign,
        ];
  const geometryChanged = !same(geometry(before), geometry(after));
  const annotation = (container: ContainerItemDto): unknown =>
    container.type === "Row" ? null : (container.safety_critical ?? null);
  return {
    id,
    change: "modified",
    geometryChanged,
    safetyCritical,
    // A layout change can move an item the solver places, and a background change can repaint
    // any golden node: flagged whenever there is one, too often rather than not at all.
    goldenAffected:
      !same(annotation(before), annotation(after)) ||
      (flowGolden && geometryChanged) ||
      (anyGolden && before.background !== after.background),
  };
}

/** Diffs `current` against the loaded `initial` document, entry per changed node or container (matched by
 * id — a rename therefore reads as removed + added, which is also what its golden evidence does). */
export function diffScreens(initial: ScreenDefinitionDto, current: ScreenDefinitionDto): ScreenDiff {
  const before = snapshot(initial);
  const after = snapshot(current);
  const entries: ChangeEntry[] = [];

  const flowGolden = hasFlowGolden(before) || hasFlowGolden(after);
  const anyGolden = hasAnyGolden(before) || hasAnyGolden(after);

  const nodeIds = new Set([...before.nodes.keys(), ...after.nodes.keys()]);
  for (const id of nodeIds) {
    const old = before.nodes.get(id);
    const now = after.nodes.get(id);
    const entry = nodeEntry(id, old, now);
    if (entry) {
      // A flow child that appears, goes or changes size can move the items placed around it.
      const flow = (old ?? now)?.position === null || now?.position === null;
      if (flow && flowGolden && (!old || !now || entry.geometryChanged)) {
        entry.goldenAffected = true;
      }
      entries.push(entry);
    }
  }
  const containerIds = new Set([...before.containers.keys(), ...after.containers.keys()]);
  for (const id of containerIds) {
    const entry = containerEntry(id, before.containers.get(id), after.containers.get(id), flowGolden, anyGolden);
    if (entry) {
      entries.push(entry);
    }
  }

  const screenChanged =
    !same(initial.layout, current.layout) || !same(initial.declared_surface, current.declared_surface);
  return { entries, screenChanged };
}

/** True when any change in the diff invalidates golden references / ColorHash baselines — the
 * condition for the persistent "CI re-approval required" banner. */
export function hasGoldenImpact(diff: ScreenDiff): boolean {
  return diff.entries.some((entry) => entry.goldenAffected);
}

/** One human-readable line for a change entry — shared by the wave-S14 changes drawer and the
 * wave-S15 proposal dialog's prefilled description. */
export function describeChange(entry: ChangeEntry): string {
  const verb =
    entry.change === "added"
      ? "added"
      : entry.change === "removed"
        ? "removed"
        : entry.geometryChanged
          ? "moved/resized"
          : "edited";
  const flags = `${entry.safetyCritical ? " \u{1F6E1} safety-critical" : ""}${
    entry.goldenAffected ? " ⚠ golden references affected" : ""
  }`;
  return `${verb} ${entry.id}${flags}`;
}

/** The total number of changed items a diff represents — nodes and containers plus the screen-level
 * layout/surface change, if any. Used to gate the "Propose change" button and label the drawer. */
export function changeCount(diff: ScreenDiff): number {
  return diff.entries.length + (diff.screenChanged ? 1 : 0);
}
