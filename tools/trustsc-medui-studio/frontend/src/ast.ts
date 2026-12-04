// Pure AST helpers (ADR-022 wave S11): finding, updating, and interpreting nodes in the
// client-held ScreenDefinitionDto document. No DOM here on purpose — editor.ts owns the
// interactive/DOM side, this file is the part that's actually worth reasoning about in
// isolation (and the part a future test runner, if one lands, would target first).

import type {
  Bounds,
  ChildDto,
  ContainerItemDto,
  CompiledSummary,
  ContainerType,
  DimensionDto,
  NodeDefinitionDto,
  NodeKindDto,
  ScreenDefinitionDto,
  ScreenItemDto,
} from "./api.js";

/** The compiler's bound on containers enclosing each other (ADR-029 §2). */
const MAX_CONTAINER_DEPTH = 4;

export function isContainer(item: ChildDto | ScreenItemDto): item is ContainerItemDto {
  return "type" in item && item.type !== "Component";
}

/** True only for nodes the canvas can drag/resize: the parser requires fixed `width`/`height`
 * whenever `position:` is present (see `parse_component_properties` in the governed crate), so
 * "absolutely positioned" and "fixed px dimensions" are the same condition in practice — both
 * are still checked explicitly since a client-constructed AST could in principle violate that
 * pairing (e.g. mid-edit) even though a compiled one never does. */
export function isDraggable(node: NodeDefinitionDto): boolean {
  return node.position !== null && node.width.kind === "Px" && node.height.kind === "Px";
}

export function dimensionPx(dimension: DimensionDto): number | null {
  return dimension.kind === "Px" ? dimension.value : null;
}

/** True for a *compiled* node's kind that names a container's synthesized background — Panels are
 * compiler-synthesized only (component-dictionary.md: id is always `{row_id}-background`) and
 * never appear in the AST at all, so they can't be looked up via `findNode`. */
export function isSyntheticPanel(kind: NodeKindDto): boolean {
  return kind.kind === "Panel";
}

const PANEL_ID_SUFFIX = "-background";

/** Recovers the owning container's id from a synthesized Panel's compiled node id, so clicking a
 * background selects the container. */
export function containerIdFromPanelId(panelId: string): string {
  return panelId.endsWith(PANEL_ID_SUFFIX) ? panelId.slice(0, -PANEL_ID_SUFFIX.length) : panelId;
}

/** Every leaf and container of the screen, at any depth, in document order. */
export function walkItems(screen: ScreenDefinitionDto): (ChildDto | ScreenItemDto)[] {
  const found: (ChildDto | ScreenItemDto)[] = [];
  const walk = (items: (ChildDto | ScreenItemDto)[]): void => {
    for (const item of items) {
      found.push(item);
      if (isContainer(item)) {
        walk(item.children);
      }
    }
  };
  walk(screen.items);
  return found;
}

/** Finds a leaf by id at any depth. Containers have no `kind` and are never returned here. */
export function findNode(screen: ScreenDefinitionDto, nodeId: string): NodeDefinitionDto | null {
  for (const item of walkItems(screen)) {
    if (!isContainer(item) && item.id === nodeId) {
      return item;
    }
  }
  return null;
}

export function findContainer(screen: ScreenDefinitionDto, id: string): ContainerItemDto | null {
  for (const item of walkItems(screen)) {
    if (isContainer(item) && item.id === id) {
      return item;
    }
  }
  return null;
}

/** Rebuilds the tree with each item replaced by `edit(item)`; `null` removes it. Untouched
 * branches, and an untouched screen, are returned by reference. */
function mapItems<T extends ChildDto | ScreenItemDto>(items: T[], edit: (item: T) => T | null): T[] {
  let changed = false;
  const next: T[] = [];
  for (const item of items) {
    let edited = edit(item);
    if (edited === item && isContainer(item)) {
      const children = mapItems(item.children, edit as unknown as (child: ChildDto) => ChildDto | null);
      if (children !== item.children) {
        edited = { ...item, children } as T;
      }
    }
    changed = changed || edited !== item;
    if (edited !== null) {
      next.push(edited);
    }
  }
  return changed ? next : items;
}

function withItems(screen: ScreenDefinitionDto, items: ScreenItemDto[]): ScreenDefinitionDto {
  return items === screen.items ? screen : { ...screen, items };
}

/** Returns a new `ScreenDefinitionDto` with `nodeId`'s leaf replaced by `updater(node)`; the same
 * `screen`, by reference, when the id names no leaf. */
export function updateNode(
  screen: ScreenDefinitionDto,
  nodeId: string,
  updater: (node: NodeDefinitionDto) => NodeDefinitionDto,
): ScreenDefinitionDto {
  return withItems(
    screen,
    mapItems(screen.items, (item) => {
      if (isContainer(item) || item.id !== nodeId) {
        return item;
      }
      // A top-level leaf keeps its `Component` tag, a child has none.
      return ("type" in item ? { ...updater(item), type: item.type } : updater(item)) as ScreenItemDto;
    }),
  );
}

/** `updateNode`'s counterpart for a container's own fields. */
export function updateContainer(
  screen: ScreenDefinitionDto,
  id: string,
  updater: (container: ContainerItemDto) => ContainerItemDto,
): ScreenDefinitionDto {
  return withItems(
    screen,
    mapItems(screen.items, (item) => (isContainer(item) && item.id === id ? updater(item) : item)),
  );
}

/** Mirrors the parser's `parse_identifier`: non-empty, ASCII alphanumerics plus `_` and `-`.
 * Used for inline id validation in the inspector, so a bad rename is rejected at the field
 * instead of surfacing as a compile diagnostic on the whole document. */
export function isValidIdentifier(id: string): boolean {
  return id.length > 0 && /^[A-Za-z0-9_-]+$/.test(id);
}

/** Every identifier already taken in the screen, at any depth. The compiler rejects duplicate ids
 * wherever they appear. */
export function collectIds(screen: ScreenDefinitionDto): Set<string> {
  return new Set(walkItems(screen).map((item) => item.id));
}

/** A fresh unique id for a palette-dropped node: the widget kind in kebab-case plus the first
 * free counter (`label-1`, `critical-button-2`, ...), never colliding with any existing id. */
export function generateNodeId(screen: ScreenDefinitionDto, kindName: string): string {
  const prefix = kindName.replace(/([a-z0-9])([A-Z])/g, "$1-$2").toLowerCase();
  const taken = collectIds(screen);
  for (let n = 1; ; n++) {
    const candidate = `${prefix}-${n}`;
    if (!taken.has(candidate)) {
      return candidate;
    }
  }
}

/** The ids of the containers around and including `id`, outermost first; empty if unknown. */
function containerPath(items: (ChildDto | ScreenItemDto)[], id: string): ContainerItemDto[] {
  for (const item of items) {
    if (!isContainer(item)) {
      continue;
    }
    if (item.id === id) {
      return [item];
    }
    const below = containerPath(item.children, id);
    if (below.length > 0) {
      return [item, ...below];
    }
  }
  return [];
}

/** Why `kind` cannot go into the container `parentId`, or `null` if the nesting rules allow it. */
export function cannotNestReason(screen: ScreenDefinitionDto, parentId: string, kind: string): string | null {
  const path = containerPath(screen.items, parentId);
  const isContainerKind = ["Row", "Column", "Grid", "Overlay"].includes(kind);
  if (isContainerKind && path.length >= MAX_CONTAINER_DEPTH) {
    return `at most ${MAX_CONTAINER_DEPTH} containers can enclose each other`;
  }
  if (kind === ("Row" satisfies ContainerType) && path.some((container) => container.type === "Row")) {
    return "a Row cannot be inside a Row";
  }
  return null;
}

/** The container a point falls in, following paint order: at each level the last child holding the
 * point wins, since it is painted over its earlier siblings, and only then is its inside searched.
 * A leaf painted there ends the search at its parent. */
export function containerAt(
  screen: ScreenDefinitionDto,
  compiled: CompiledSummary,
  x: number,
  y: number,
): string | null {
  const bounds = new Map<string, Bounds>();
  for (const entry of [...compiled.nodes, ...compiled.containers]) {
    bounds.set(entry.id, entry.bounds);
  }
  const holds = (id: string): boolean => {
    const rect = bounds.get(id);
    return !!rect && x >= rect.x && y >= rect.y && x < rect.x + rect.w && y < rect.y + rect.h;
  };
  const search = (items: (ChildDto | ScreenItemDto)[]): string | null => {
    for (let index = items.length - 1; index >= 0; index--) {
      const item = items[index];
      if (item && holds(item.id)) {
        return isContainer(item) ? (search(item.children) ?? item.id) : null;
      }
    }
    return null;
  };
  return search(screen.items);
}

/** Appends `item` as the last child of the container `parentId`, or to the screen when `null`. A
 * leaf placed in a container is in its flow, so it carries no tag. */
export function appendItem(
  screen: ScreenDefinitionDto,
  item: NodeDefinitionDto | ContainerItemDto,
  parentId: string | null,
): ScreenDefinitionDto {
  if (parentId === null) {
    const top: ScreenItemDto = "type" in item ? item : { ...item, type: "Component" };
    return { ...screen, items: [...screen.items, top] };
  }
  return updateContainer(screen, parentId, (container) => ({
    ...container,
    children: [...container.children, item],
  }));
}

/** Returns a new screen without the item `id`, at any depth; the same `screen`, by reference, when
 * the id names nothing. */
export function removeItem(screen: ScreenDefinitionDto, id: string): ScreenDefinitionDto {
  return withItems(
    screen,
    mapItems(screen.items, (item) => (item.id === id ? null : item)),
  );
}

/** Grid-snaps a coordinate/length to the nearest multiple of `grid` (8px, matching the examples'
 * coordinate style) unless `disabled` (Shift held), in which case the value passes through
 * unchanged. Always clamped to >= 0 either way: positions/sizes can never go negative. */
export function snap(value: number, grid: number, disabled: boolean): number {
  const snapped = disabled ? value : Math.round(value / grid) * grid;
  return Math.max(0, snapped);
}

/** The bounds a node's *own* AST fields (position + fixed px width/height) describe, independent
 * of any compiled result. Used to draw the "proposed" rect for a node currently being edited when
 * the last compile attempt failed — the last-good compiled bounds are stale by definition once an
 * edit has been proposed on top of them. `null` for a non-draggable (flow) node: it has no
 * absolute position to draw. */
export function proposedBounds(node: NodeDefinitionDto): Bounds | null {
  if (node.position === null) {
    return null;
  }
  const width = dimensionPx(node.width);
  const height = dimensionPx(node.height);
  if (width === null || height === null) {
    return null;
  }
  const [x, y] = node.position;
  return { x, y, w: width, h: height };
}

/** Wave S11's "convert to absolute" context-menu action: pins a flow node's *current compiled*
 * bounds as its new `position:` + fixed px `width:`/`height:` — visually lossless (the node
 * doesn't move on the next render) and a small, clean diff once the screen is eventually
 * serialized. */
export function convertToAbsolute(screen: ScreenDefinitionDto, nodeId: string, bounds: Bounds): ScreenDefinitionDto {
  return updateNode(screen, nodeId, (node) => ({
    ...node,
    position: [bounds.x, bounds.y],
    width: { kind: "Px", value: bounds.w },
    height: { kind: "Px", value: bounds.h },
  }));
}
