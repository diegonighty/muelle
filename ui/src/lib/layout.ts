// How panels share an area. A layout is a tree that never changes: every
// operation returns a new one.
import type { Arrangement } from "./api";

export type Direction = "row" | "column";
export type Edge = "left" | "right" | "top" | "bottom";
export type Zone = Edge | "center";

/** Panels in the same place, like tabs. One of them is visible. */
export interface Group {
  readonly type: "group";
  readonly id: string;
  readonly panels: readonly string[];
  readonly active: string;
}

/** Parts next to each other. Sizes are shares that add up to one. */
export interface Split {
  readonly type: "split";
  readonly id: string;
  readonly direction: Direction;
  readonly children: readonly Node[];
  readonly sizes: readonly number[];
}

export type Node = Group | Split;

export interface Target {
  /** `null` means the whole layout. */
  group: string | null;
  zone: Zone;
  /** Place among the panels of the group, for the center. Last by default. */
  index?: number;
}

export const group = (panels: readonly string[], active = panels[0] ?? ""): Group => ({
  type: "group",
  id: crypto.randomUUID(),
  panels,
  active,
});

/**
 * Puts parts next to each other. A part that is split in the same direction
 * hands over its own parts, so that all of them can be resized together.
 */
export function split(
  direction: Direction,
  parts: readonly { node: Node; size: number }[],
  id: string = crypto.randomUUID(),
): Node {
  const flat = parts.flatMap(({ node, size }) =>
    node.type === "split" && node.direction === direction
      ? node.children.map((child, index) => ({ node: child, size: size * (node.sizes[index] ?? 0) }))
      : [{ node, size }],
  );
  const [first] = flat;
  if (first && flat.length === 1) return first.node;
  const total = flat.reduce((sum, part) => sum + part.size, 0);
  return {
    type: "split",
    id,
    direction,
    children: flat.map((part) => part.node),
    sizes: flat.map((part) => part.size / total),
  };
}

const evenly = (nodes: readonly Node[]) => nodes.map((node) => ({ node, size: 1 }));

export function groupsOf(node: Node | null): Group[] {
  if (!node) return [];
  return node.type === "group" ? [node] : node.children.flatMap(groupsOf);
}

export const panelsOf = (node: Node | null): string[] =>
  groupsOf(node).flatMap((each) => each.panels);

export const groupOf = (node: Node | null, panel: string): Group | undefined =>
  groupsOf(node).find((each) => each.panels.includes(panel));

/** Rebuilds a layout, replacing or removing its groups. */
function mapGroups(node: Node, change: (group: Group) => Node | null): Node | null {
  if (node.type === "group") return change(node);
  const parts = node.children.flatMap((child, index) => {
    const changed = mapGroups(child, change);
    return changed ? [{ node: changed, size: node.sizes[index] ?? 0 }] : [];
  });
  return parts.length > 0 ? split(node.direction, parts, node.id) : null;
}

export function remove(root: Node | null, panels: readonly string[]): Node | null {
  if (!root) return null;
  return mapGroups(root, (each) => {
    const left = each.panels.filter((panel) => !panels.includes(panel));
    if (left.length === each.panels.length) return each;
    if (left.length === 0) return null;
    const next = left[Math.min(each.panels.indexOf(each.active), left.length - 1)] ?? "";
    return { ...each, panels: left, active: left.includes(each.active) ? each.active : next };
  });
}

/** Puts a part at an edge of a node, taking the given share from it. */
function beside(node: Node, part: Node, edge: Edge, share: number): Node {
  const direction = edge === "left" || edge === "right" ? "row" : "column";
  const parts = [
    { node, size: 1 - share },
    { node: part, size: share },
  ];
  if (edge === "left" || edge === "top") parts.reverse();
  return split(direction, parts);
}

/** Adds a part that is not in the layout yet. */
export function insert(root: Node | null, part: Node, target: Target): Node {
  if (!root) return part;
  const { zone } = target;
  const known = groupsOf(root).some((each) => each.id === target.group);
  if (!known) {
    const edge = zone === "center" ? "right" : zone;
    const direction = edge === "left" || edge === "right" ? "row" : "column";
    const siblings =
      root.type === "split" && root.direction === direction ? root.children.length : 1;
    return beside(root, part, edge, 1 / (siblings + 1));
  }
  const inserted = mapGroups(root, (each) => {
    if (each.id !== target.group) return each;
    if (zone !== "center") return beside(each, part, zone, 0.5);
    const [first] = groupsOf(part);
    return {
      ...each,
      panels: each.panels.toSpliced(target.index ?? each.panels.length, 0, ...panelsOf(part)),
      active: first?.active ?? each.active,
    };
  });
  return inserted ?? part;
}

/** Shows a panel instead of the others in its group. */
export const activate = (root: Node | null, panel: string): Node | null =>
  root &&
  mapGroups(root, (each) =>
    each.panels.includes(panel) && each.active !== panel ? { ...each, active: panel } : each,
  );

/** Changes the size of a part of a split, at the expense of the next one. */
export function resize(root: Node, id: string, index: number, size: number): Node {
  if (root.type === "group") return root;
  if (root.id !== id) {
    return { ...root, children: root.children.map((child) => resize(child, id, index, size)) };
  }
  const both = (root.sizes[index] ?? 0) + (root.sizes[index + 1] ?? 0);
  return { ...root, sizes: root.sizes.with(index, size).with(index + 1, both - size) };
}

/** Arranges parts in rows of the same height. The last one may have fewer. */
export function grid(parts: readonly Node[]): Node | null {
  if (parts.length === 0) return null;
  const columns = Math.ceil(Math.sqrt(parts.length));
  const rows: Node[] = [];
  for (let start = 0; start < parts.length; start += columns) {
    rows.push(split("row", evenly(parts.slice(start, start + columns))));
  }
  return split("column", evenly(rows));
}

/** Describes a layout without the identity of its panels, to save it. */
export function describeLayout(node: Node, name: (panel: string) => string): Arrangement {
  if (node.type === "group") return { panels: node.panels.map(name) };
  const parts = node.children.map((child) => describeLayout(child, name));
  return { direction: node.direction, sizes: [...node.sizes], parts };
}

/** Builds a layout from its description, ignoring whatever makes no sense. */
export function buildLayout(
  arrangement: Arrangement,
  find: (name: string) => string | undefined,
): Node | null {
  const used = new Set<string>();
  const build = (part: Arrangement): Node | null => {
    if ("panels" in part) {
      const panels = part.panels
        .map(find)
        .filter((panel) => panel !== undefined)
        .filter((panel) => !used.has(panel) && used.add(panel));
      return panels.length > 0 ? group(panels) : null;
    }
    const parts = part.parts.flatMap((child, index) => {
      const node = build(child);
      const size = part.sizes[index] ?? 0;
      return node ? [{ node, size: size > 0 ? size : 1 / part.parts.length }] : [];
    });
    return parts.length > 0 ? split(part.direction === "row" ? "row" : "column", parts) : null;
  };
  return build(arrangement);
}
