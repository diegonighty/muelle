import { describe, expect, it } from "vitest";
import en from "../locales/en.json";
import { formatBytes, formatDuration, formatMode, revealHidden } from "./format";
import { baseName, folderDepth, joinPath, parseWorkingDirectory } from "./paths";
import { emptySelection, select } from "./selection";

const catalogs = import.meta.glob<Record<string, string>>("../locales/*.json", {
  eager: true,
  import: "default",
});
const placeholders = (text: string) => (text.match(/\{\w+\}/g) ?? []).sort();

describe("locales", () => {
  for (const [path, messages] of Object.entries(catalogs)) {
    it(`${path} has the same messages as English`, () => {
      expect(Object.keys(messages).sort()).toEqual(Object.keys(en).sort());
    });
    it(`${path} uses the same placeholders as English`, () => {
      for (const [key, text] of Object.entries(en)) {
        expect(placeholders(messages[key] ?? ""), key).toEqual(placeholders(text));
      }
    });
  }
});

describe("format", () => {
  it("keeps one decimal only for small values", () => {
    expect(formatBytes(1536, "en")).toBe("1.5 KB");
    expect(formatBytes(20 * 1024 * 1024, "en")).toBe("20 MB");
  });
  it("shows hours only when needed", () => {
    expect(formatDuration(65)).toBe("1:05");
    expect(formatDuration(3661)).toBe("1:01:01");
  });
  it("reveals characters that could disguise a command", () => {
    expect(revealHidden("ls\n\trm \u202e\u001b[2K\r")).toBe("ls\n\trm \\u{202e}\\u{1b}[2K\\u{d}");
  });
  it("prints permissions like ls", () => {
    expect(formatMode(0o754)).toBe("rwxr-xr--");
  });
});

describe("paths", () => {
  it("joins with the separator in use", () => {
    expect(joinPath("C:\\", "x")).toBe("C:\\x");
    expect(joinPath("/var", "x")).toBe("/var/x");
  });
  it("knows whether a folder is deeper than another", () => {
    expect(folderDepth("/", "/var")).toBe(1);
    expect(folderDepth("C:\\a\\b", "C:\\a")).toBe(-1);
    expect(folderDepth("/var", "/var2")).toBe(0);
  });
  it("finds the last component", () => {
    expect(baseName("C:\\a\\b\\")).toBe("b");
  });
  it("understands OSC 7 and rejects anything else", () => {
    expect(parseWorkingDirectory("file://host/var/my%20site")).toBe("/var/my site");
    expect(parseWorkingDirectory("https://host/var")).toBeNull();
    expect(parseWorkingDirectory("nonsense")).toBeNull();
  });
});

describe("select", () => {
  const order = ["a", "b", "c", "d"];
  const plain = { toggle: false, range: false };
  it("replaces the selection on a plain click", () => {
    const first = select(order, emptySelection(), "a", plain);
    expect([...select(order, first, "c", plain).names]).toEqual(["c"]);
  });
  it("extends from the anchor in both directions", () => {
    const first = select(order, emptySelection(), "c", plain);
    const range = select(order, first, "a", { toggle: false, range: true });
    expect([...range.names]).toEqual(["a", "b", "c"]);
  });
  it("toggles single rows", () => {
    const first = select(order, emptySelection(), "a", plain);
    const both = select(order, first, "b", { toggle: true, range: false });
    expect([...select(order, both, "a", { toggle: true, range: false }).names]).toEqual(["b"]);
  });
});
