import { describe, expect, it } from "vitest";
import {
  type Node,
  activate,
  buildLayout,
  describeLayout,
  grid,
  group,
  groupOf,
  groupsOf,
  insert,
  panelsOf,
  remove,
  resize,
  split,
} from "./layout";

/** Writes a layout in one line, such as `row(a 0.5, b+c 0.5)`. */
function draw(node: Node | null): string {
  if (!node) return "nothing";
  if (node.type === "group") return node.panels.join("+");
  const parts = node.children.map((child, i) => `${draw(child)} ${+(node.sizes[i] ?? 0).toFixed(3)}`);
  return `${node.direction}(${parts.join(", ")})`;
}

const row = (...names: string[]) =>
  split("row", names.map((name) => ({ node: group([name]), size: 1 })));
const idOf = (node: Node | null, panel: string) => groupOf(node, panel)?.id ?? null;

describe("insert", () => {
  it("fills an empty layout", () => {
    expect(draw(insert(null, group(["a"]), { group: null, zone: "left" }))).toBe("a");
  });
  it("halves the group next to it, and leaves the others alone", () => {
    const root = row("a", "b");
    const next = insert(root, group(["c"]), { group: idOf(root, "b"), zone: "left" });
    expect(draw(next)).toBe("row(a 0.5, c 0.25, b 0.25)");
  });
  it("splits a group in the other direction", () => {
    const root = row("a", "b");
    const next = insert(root, group(["c"]), { group: idOf(root, "b"), zone: "top" });
    expect(draw(next)).toBe("row(a 0.5, column(c 0.5, b 0.5) 0.5)");
  });
  it("gives a fair share at the edge of the whole layout", () => {
    const next = insert(row("a", "b"), group(["c"]), { group: null, zone: "right" });
    expect(draw(next)).toBe("row(a 0.333, b 0.333, c 0.333)");
  });
  it("adds to a group in the place asked for, and shows it", () => {
    const root = group(["a", "b"]);
    const next = insert(root, group(["c"]), { group: root.id, zone: "center", index: 1 });
    expect(draw(next)).toBe("a+c+b");
    expect(groupOf(next, "c")?.active).toBe("c");
  });
});

describe("remove", () => {
  it("gives the space to the others and drops empty levels", () => {
    const root = split("column", [
      { node: group(["a"]), size: 0.5 },
      { node: row("b", "c"), size: 0.5 },
    ]);
    expect(draw(remove(root, ["b"]))).toBe("column(a 0.5, c 0.5)");
    expect(draw(remove(root, ["a"]))).toBe("row(b 0.5, c 0.5)");
    expect(remove(root, ["a", "b", "c"])).toBeNull();
  });
  it("joins levels that end up in the same direction", () => {
    const inner = split("column", [
      { node: group(["b"]), size: 0.5 },
      { node: row("c", "d"), size: 0.5 },
    ]);
    const root = split("row", [
      { node: group(["a"]), size: 0.5 },
      { node: inner, size: 0.5 },
    ]);
    expect(draw(remove(root, ["b"]))).toBe("row(a 0.5, c 0.25, d 0.25)");
  });
  it("shows a neighbor when the visible panel leaves", () => {
    expect(groupsOf(remove(group(["a", "b", "c"], "b"), ["b"]))[0]?.active).toBe("c");
    expect(groupsOf(remove(group(["a", "b"], "b"), ["b"]))[0]?.active).toBe("a");
  });
});

describe("resize", () => {
  it("only changes a part and the next one", () => {
    const root = row("a", "b", "c", "d");
    expect(draw(resize(root, root.id, 1, 0.4))).toBe("row(a 0.25, b 0.4, c 0.1, d 0.25)");
  });
});

describe("activate", () => {
  it("shows a panel without moving anything", () => {
    const next = activate(group(["a", "b"]), "b");
    expect([draw(next), groupOf(next, "b")?.active]).toEqual(["a+b", "b"]);
  });
});

describe("grid", () => {
  const cells = (...names: string[]) => names.map((name) => group([name]));
  it("is as square as possible", () => {
    expect(draw(grid(cells("a", "b")))).toBe("row(a 0.5, b 0.5)");
    expect(draw(grid(cells("a", "b", "c", "d")))).toBe(
      "column(row(a 0.5, b 0.5) 0.5, row(c 0.5, d 0.5) 0.5)",
    );
    expect(draw(grid(cells("a", "b", "c")))).toBe("column(row(a 0.5, b 0.5) 0.5, c 0.5)");
  });
});

describe("saved layouts", () => {
  const find = (name: string) => (["a", "b", "c"].includes(name) ? name : undefined);
  it("come back as they were", () => {
    const root = insert(row("a", "b"), group(["c"]), { group: null, zone: "top" });
    expect(draw(buildLayout(describeLayout(root, String), find))).toBe(draw(root));
  });
  it("ignore what is unknown or repeated", () => {
    const saved = {
      direction: "row",
      sizes: [0.5, -1],
      parts: [{ panels: ["a", "x"] }, { panels: ["a", "b"] }, { panels: ["x"] }],
    };
    expect(panelsOf(buildLayout(saved, find))).toEqual(["a", "b"]);
    expect(buildLayout({ panels: ["x"] }, find)).toBeNull();
  });
});
