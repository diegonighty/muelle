import type { ITheme } from "@xterm/xterm";

/** Names of the blocks in themes.css. */
export const THEMES = ["oled", "slate"] as const;

/** Builds the terminal palette from the colors of the current theme. */
export function terminalTheme(): ITheme {
  const styles = getComputedStyle(document.documentElement);
  const color = (name: string) => styles.getPropertyValue(`--term-${name}`).trim();
  return {
    background: color("background"),
    foreground: color("foreground"),
    cursor: color("foreground"),
    cursorAccent: color("background"),
    selectionBackground: color("selection"),
    scrollbarSliderBackground: color("selection"),
    scrollbarSliderHoverBackground: color("bright-black"),
    scrollbarSliderActiveBackground: color("bright-black"),
    black: color("black"),
    red: color("red"),
    green: color("green"),
    yellow: color("yellow"),
    blue: color("blue"),
    magenta: color("magenta"),
    cyan: color("cyan"),
    white: color("white"),
    brightBlack: color("bright-black"),
    brightRed: color("bright-red"),
    brightGreen: color("bright-green"),
    brightYellow: color("bright-yellow"),
    brightBlue: color("bright-blue"),
    brightMagenta: color("bright-magenta"),
    brightCyan: color("bright-cyan"),
    brightWhite: color("bright-white"),
  };
}
