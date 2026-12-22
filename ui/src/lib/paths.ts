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
