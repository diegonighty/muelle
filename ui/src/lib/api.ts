// Typed access to the commands in src-tauri/src/commands.
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/** How the panels of a connection share the window. */
export type Arrangement =
  | { direction: string; sizes: number[]; parts: Arrangement[] }
  | { panels: string[] };

export interface Settings {
  general: { language: string; confirmDelete: boolean; showHidden: boolean };
  appearance: {
    theme: string;
    view: "terminal" | "both" | "files";
    layout: "stacked" | "side";
    splitRatio: number;
    /** As it was last left. Without it, the three values above decide. */
    arrangement: Arrangement | null;
  };
  terminal: {
    termType: string;
    fontFamily: string;
    fontSize: number;
    lineHeight: number;
    scrollback: number;
    cursorBlink: boolean;
    flowControlBytes: number;
  };
  connection: {
    defaultPort: number;
    connectTimeoutSecs: number;
    keepaliveIntervalSecs: number;
    keepaliveMax: number;
    windowBytes: number;
    knownHostsPath: string;
    agentPath: string | null;
  };
  transfers: {
    parallelJobs: number;
    channels: number;
    filesPerChannel: number;
    requestsInFlight: number;
    requestBytes: number;
    requestTimeoutSecs: number;
    bufferBytes: number;
    progressIntervalMs: number;
    partialSuffix: string;
    preserveTimes: boolean;
  };
  editing: {
    editor: string | null;
    systemEditors: Record<"windows" | "macos" | "linux", string[][]>;
    watchIntervalMs: number;
    maxFileBytes: number;
  };
  updates: { checkAutomatically: boolean };
  agent: {
    enabled: boolean;
    approvalTimeoutSecs: number;
    commandTimeoutSecs: number;
    maxCommandTimeoutSecs: number;
    maxOutputBytes: number;
  };
}

export type Auth = { method: "key"; path: string } | { method: "password" | "agent" | "none" };

export type AgentAccess = "off" | "ask" | "lowRisk" | "always";

export interface Profile {
  id: string;
  name: string;
  group: string;
  host: string;
  port: number;
  username: string;
  auth: Auth;
  localDirectory: string | null;
  remoteDirectory: string | null;
  agentAccess: AgentAccess;
  /** Commands agents may run without asking, compared literally. */
  agentCommands: string[];
  /** Let agents act as whoever is using the open terminal, such as root after `su`. */
  agentFollowsTerminal: boolean;
}

export interface Entry {
  name: string;
  kind: "directory" | "file" | "other";
  link: boolean;
  hidden: boolean;
  size: number;
  modified: number | null;
  mode: number | null;
}

export interface Listing {
  path: string;
  parent: string | null;
  entries: Entry[];
  freeBytes: number | null;
}

export interface HostKey {
  host: string;
  port: number;
  algorithm: string;
  fingerprint: string;
  publicKey: string;
}

export interface AppError {
  code: string;
  message: string;
  hostKey: HostKey | null;
  secret: "password" | "passphrase" | null;
}

export type Direction = "upload" | "download";

export interface TransferRequest {
  direction: Direction;
  source: string;
  destination: string;
  overwrite: boolean;
}

export interface Transfer extends TransferRequest {
  id: string;
  session: string;
  name: string;
  state: "queued" | "running" | "paused" | "completed" | "failed" | "cancelled";
  bytesDone: number;
  bytesTotal: number;
  filesDone: number;
  filesTotal: number;
  skipped: number;
  bytesPerSecond: number;
  error: AppError | null;
}

export interface Bootstrap {
  settings: Settings;
  profiles: Profile[];
  localRoots: string[];
  version: string;
  /** Program that agents start, followed by the argument `mcp`. */
  executable: string;
  agentLog: string;
  /** Whether files can be dragged to other programs. */
  dragOut: boolean;
  /** Whether the system can list programs and ask for one. */
  openWith: boolean;
  /** Whether there are updates for this system. */
  updates: boolean;
}

/** Bytes of an update. The total may not be known. */
export interface UpdateProgress {
  downloaded: number;
  total: number | null;
}

/** A program that may be chosen as the editor. */
export interface Program {
  name: string;
  path: string;
  /** Whether the system suggests it. */
  recommended: boolean;
  icon: string | null;
}

/** Something to know about a remote file that is open in an editor. */
export interface EditNotice {
  id: string;
  name: string;
  server: string;
  /** A conflict expects an answer. */
  kind: "conflict" | "waiting";
}

export type DragEnd = "dropped" | "cancelled" | "returned";

export type AgentRequest =
  | { action: "runCommand"; command: string }
  | {
      action: "upload" | "download";
      source: string;
      destination: string;
      overwrite: boolean;
    };

/** Something an AI agent may only do if the user allows it. */
export interface AgentQuestion {
  id: string;
  profile: string;
  server: string;
  request: AgentRequest;
  /** Who it would run as, if not the user of the connection. */
  account: string | null;
}

/** `null` means this computer. */
export type Place = string | null;

export type TerminalMessage = ArrayBuffer | { status: number | null };

/** Turns anything thrown by a command into an `AppError`. */
export function asError(value: unknown): AppError {
  if (typeof value === "object" && value !== null && "code" in value) return value as AppError;
  return { code: "unexpected", message: String(value), hostKey: null, secret: null };
}

export const api = {
  bootstrap: () => invoke<Bootstrap>("bootstrap"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),

  saveProfile: (profile: Profile) => invoke<Profile[]>("save_profile", { profile }),
  deleteProfile: (id: string) => invoke<Profile[]>("delete_profile", { id }),

  connect: (profileId: string, secret: string | null, remember: boolean) =>
    invoke<string>("connect", { profileId, secret, remember }),
  trustHost: (hostKey: HostKey) => invoke<void>("trust_host", { hostKey }),
  disconnect: (session: string) => invoke<void>("disconnect", { session }),

  openTerminal(
    session: string,
    columns: number,
    rows: number,
    onMessage: (message: TerminalMessage) => void,
  ) {
    const onEvent = new Channel<TerminalMessage>(onMessage);
    return invoke<void>("open_terminal", { session, columns, rows, onEvent });
  },
  writeTerminal: (session: string, data: string) =>
    invoke<void>("write_terminal", { session, data }),
  resizeTerminal: (session: string, columns: number, rows: number) =>
    invoke<void>("resize_terminal", { session, columns, rows }),
  acknowledgeTerminal: (session: string, bytes: number) =>
    invoke<void>("acknowledge_terminal", { session, bytes }),

  list: (session: Place, path: string) => invoke<Listing>("list_directory", { session, path }),
  createDirectory: (session: Place, directory: string, name: string) =>
    invoke<void>("create_directory", { session, directory, name }),
  rename: (session: Place, directory: string, from: string, to: string) =>
    invoke<void>("rename_entry", { session, directory, from, to }),
  delete: (session: Place, directory: string, names: string[]) =>
    invoke<void>("delete_entries", { session, directory, names }),

  addTransfers: (session: string, requests: TransferRequest[]) =>
    invoke<void>("add_transfers", { session, requests }),
  pauseTransfer: (id: string) => invoke<void>("pause_transfer", { id }),
  resumeTransfer: (id: string, session: string, overwrite: boolean) =>
    invoke<void>("resume_transfer", { id, session, overwrite }),
  cancelTransfer: (id: string) => invoke<void>("cancel_transfer", { id }),
  clearFinishedTransfers: () => invoke<void>("clear_finished_transfers"),
  dragOut: (window: string, session: Place, paths: string[]) =>
    invoke<DragEnd>("drag_out", { window, session, paths }),
  hasPointer: (window: string) => invoke<boolean>("has_pointer", { window }),
  windowAtPointer: () =>
    invoke<{ label: string; x: number; y: number } | null>("window_at_pointer"),
  onDragOutFailed: (handle: (error: AppError) => void) =>
    listen<AppError>("drag-out-failed", ({ payload }) => handle(payload)),

  editFile: (session: Place, path: string) => invoke<void>("edit_file", { session, path }),
  openWith: (window: string, path: string) => invoke<void>("open_with", { window, path }),
  listEditors: () => invoke<Program[]>("list_editors"),
  answerEdit: (id: string, replace: boolean) => invoke<void>("answer_edit", { id, replace }),
  onEditNotice: (handle: (notice: EditNotice) => void) =>
    listen<EditNotice>("edit-notice", ({ payload }) => handle(payload)),

  /** Returns the newer version, if there is one. */
  checkUpdate: () => invoke<string | null>("check_update"),
  /** Only returns if it fails: otherwise Muelle closes and opens again. */
  installUpdate: (handle: (progress: UpdateProgress) => void) =>
    invoke<void>("install_update", { onProgress: new Channel<UpdateProgress>(handle) }),

  answerAgent: (id: string, allow: boolean) => invoke<void>("answer_agent", { id, allow }),
  onAgentRequest: (handle: (question: AgentQuestion) => void) =>
    listen<AgentQuestion>("agent-request", ({ payload }) => handle(payload)),
  onAgentRequestEnded: (handle: (id: string) => void) =>
    listen<string>("agent-request-ended", ({ payload }) => handle(payload)),

  onTransfer: (handle: (transfer: Transfer) => void) =>
    listen<Transfer>("transfer", ({ payload }) => handle(payload)),
};
