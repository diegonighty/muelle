export interface Selection {
  names: Set<string>;
  /** Where range selections start. */
  anchor: string | null;
  /** The row the keyboard is on. */
  cursor: string | null;
}

export const emptySelection = (): Selection => ({ names: new Set(), anchor: null, cursor: null });

/** Applies a click or key press to a selection, as file managers do. */
export function select(
  order: string[],
  current: Selection,
  name: string,
  keys: { toggle: boolean; range: boolean },
): Selection {
  if (keys.range && current.anchor !== null) {
    const from = order.indexOf(current.anchor);
    const to = order.indexOf(name);
    if (from >= 0 && to >= 0) {
      const names = new Set(order.slice(Math.min(from, to), Math.max(from, to) + 1));
      return { names, anchor: current.anchor, cursor: name };
    }
  }
  if (keys.toggle) {
    const names = new Set(current.names);
    if (!names.delete(name)) names.add(name);
    return { names, anchor: name, cursor: name };
  }
  return { names: new Set([name]), anchor: name, cursor: name };
}
