import en from "../locales/en.json";

export type Key = keyof typeof en;
type Messages = Record<Key, string>;

// Adding a file to locales/ is all it takes to support another language.
const modules = import.meta.glob<Messages>("../locales/*.json", { eager: true, import: "default" });
const catalogs = new Map(
  Object.entries(modules).map(([path, messages]) => [
    path.replace(/^.*\/(.+)\.json$/, "$1"),
    messages,
  ]),
);

const FALLBACK = "en";

export const languages = [...catalogs.keys()].sort();

const current = $state({ language: FALLBACK });

/** Picks a catalog. `auto` follows the operating system. */
export function setLanguage(preference: string) {
  const candidates =
    preference === "auto" ? navigator.languages.map((tag) => tag.split("-")[0] ?? "") : [preference];
  current.language = candidates.find((name) => catalogs.has(name)) ?? FALLBACK;
  document.documentElement.lang = current.language;
}

export function language(): string {
  return current.language;
}

/** Name of a language, in that language. */
export function languageName(tag: string): string {
  const name = new Intl.DisplayNames([tag], { type: "language" }).of(tag) ?? tag;
  return name.charAt(0).toLocaleUpperCase(tag) + name.slice(1);
}

/** Translates a message and fills in its `{placeholders}`. */
export function t(key: Key, values: Record<string, string | number> = {}): string {
  const message = catalogs.get(current.language)?.[key] ?? en[key];
  return message.replace(/\{(\w+)\}/g, (whole, name: string) => {
    const value = values[name];
    if (value === undefined) return whole;
    return typeof value === "number" ? value.toLocaleString(current.language) : value;
  });
}

type Plural = Key extends infer K ? (K extends `${infer Base}.other` ? Base : never) : never;

/** Translates a message that depends on a quantity, available as `{count}`. */
export function tn(base: Plural, count: number, values: Record<string, string | number> = {}) {
  const form = new Intl.PluralRules(current.language).select(count);
  const key = `${base}.${form}`;
  return t((key in en ? key : `${base}.other`) as Key, { count, ...values });
}

export function hasMessage(key: string): key is Key {
  return key in en;
}
