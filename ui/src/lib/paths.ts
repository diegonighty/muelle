/** Joins a directory and a name with the separator the directory already uses. */
export function joinPath(directory: string, name: string): string {
  const separator = directory.includes("\\") ? "\\" : "/";
  return directory.endsWith(separator) ? directory + name : directory + separator + name;
}

export function baseName(path: string): string {
  return path.replace(/[\\/]+$/, "").replace(/^.*[\\/]/, "");
}

/** Reads the directory out of an OSC 7 report, such as `file://host/var/www`. */
export function parseWorkingDirectory(report: string): string | null {
  try {
    const url = new URL(report);
    const path = decodeURIComponent(url.pathname);
    return url.protocol === "file:" && path.startsWith("/") ? path : null;
  } catch {
    return null;
  }
}

/** Whether `to` is inside `from` (1), contains it (-1) or is elsewhere (0). */
export function folderDepth(from: string, to: string): number {
  const inside = (parent: string, child: string) =>
    child !== parent && child.startsWith(/[\\/]$/.test(parent) ? parent : parent + (child.includes("\\") ? "\\" : "/"));
  if (inside(from, to)) return 1;
  return inside(to, from) ? -1 : 0;
}
