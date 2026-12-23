import { SvelteMap } from "svelte/reactivity";
import {
  type AgentQuestion,
  type AppError,
  type Direction,
  type EditNotice,
  type Listing,
  type Place,
  type Profile,
  type Settings,
  type Transfer,
  api,
  asError,
} from "./api";
import { dialogs, reportError } from "./dialogs.svelte";
import { forget } from "./dock.svelte";
import { setLanguage, t, tn } from "./i18n.svelte";
import { Area, Panel, type PanelKind, firstLayout } from "./panels.svelte";
import { joinPath } from "./paths";
import { updates } from "./updates.svelte";
import { type Selection, emptySelection } from "./selection";

export type Side = "local" | "remote";

/** Wait for bursts of finished files before listing a folder again. */
const REFRESH_DELAY_MS = 200;
const SAVE_DELAY_MS = 400;
/** How long files that just arrived stand out. */
const FRESH_MS = 1200;

/** One side of the file manager. */
export class Pane {
  listing = $state.raw<Listing | null>(null);
  loading = $state(false);
  error = $state.raw<AppError | null>(null);
  selection = $state.raw<Selection>(emptySelection());

  /** Names that were not in this folder a moment ago. */
  fresh = $state.raw<ReadonlySet<string>>(new Set());

  /** Folders visited before and after this one, nearest last. */
  back = $state.raw<readonly string[]>([]);
  forward = $state.raw<readonly string[]>([]);

  #request = 0;
  #freshTimer: ReturnType<typeof setTimeout> | undefined;
  #refreshTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(
    readonly side: Side,
    /** `undefined` while there is no connection. */
    private readonly place: () => Place | undefined,
    private readonly fallback: () => string,
  ) {}

  get path(): string {
    return this.listing?.path ?? this.fallback();
  }

  async load(path: string, way: "new" | "back" | "forward" = "new") {
    const place = this.place();
    if (place === undefined) return;
    const request = ++this.#request;
    this.loading = true;
    try {
      const listing = await api.list(place, path);
      // A newer request makes this answer obsolete.
      if (request !== this.#request) return;
      const sameFolder = listing.path === this.listing?.path;
      if (!sameFolder && this.listing) this.#remember(this.listing.path, way);
      this.#highlight(sameFolder ? this.listing : null, listing);
      this.listing = listing;
      this.error = null;
      this.selection = sameFolder ? this.#surviving(listing) : emptySelection();
    } catch (error) {
      if (request === this.#request) this.error = asError(error);
    } finally {
      if (request === this.#request) this.loading = false;
    }
  }

  /** Returns to the previous folder, or undoes that. */
  async travel(way: "back" | "forward") {
    const path = this[way].at(-1);
    if (path !== undefined) await this.load(path, way);
  }

  refresh = () => this.load(this.path);

  refreshSoon() {
    clearTimeout(this.#refreshTimer);
    this.#refreshTimer = setTimeout(this.refresh, REFRESH_DELAY_MS);
  }

  #remember(left: string, way: "new" | "back" | "forward") {
    if (way === "back") {
      this.back = this.back.slice(0, -1);
      this.forward = [...this.forward, left];
    } else {
      this.back = [...this.back, left];
      this.forward = way === "forward" ? this.forward.slice(0, -1) : [];
    }
  }

  #highlight(before: Listing | null, after: Listing) {
    clearTimeout(this.#freshTimer);
    const known = new Set(before?.entries.map((entry) => entry.name));
    const names = before ? after.entries.filter((entry) => !known.has(entry.name)) : [];
    this.fresh = new Set(names.map((entry) => entry.name));
    this.#freshTimer = setTimeout(() => (this.fresh = new Set()), FRESH_MS);
  }

  #surviving(listing: Listing): Selection {
    const existing = new Set(listing.entries.map((entry) => entry.name));
    const keep = (name: string | null) => (name !== null && existing.has(name) ? name : null);
    const { names, anchor, cursor } = this.selection;
    return {
      names: new Set([...names].filter((name) => existing.has(name))),
      anchor: keep(anchor),
      cursor: keep(cursor),
    };
  }
}

export class SessionTab {
  readonly kind = "session";
  readonly id = crypto.randomUUID();
  profile = $state.raw() as Profile;
  status = $state<"connecting" | "ready" | "failed" | "closed">("connecting");
  session = $state<string | null>(null);
  error = $state.raw<AppError | null>(null);
  /** Folder reported by the shell, if it reports one. */
  shellDirectory = $state<string | null>(null);
  follow = $state(false);
  local: Pane;
  remote: Pane;
  readonly panels: Readonly<Record<PanelKind, Panel>>;
  /** What its tab shows. Its panels may also be somewhere else. */
  readonly area = new Area(this);

  /** Every session this tab has had. Older transfers still refer to them. */
  readonly sessions = new Set<string>();
  #disposed = false;

  constructor(profile: Profile) {
    this.profile = profile;
    this.local = new Pane(
      "local",
      () => null,
      () => this.profile.localDirectory ?? "",
    );
    this.remote = new Pane(
      "remote",
      () => this.session ?? undefined,
      () => this.profile.remoteDirectory ?? "",
    );
    this.panels = {
      terminal: new Panel(this, "terminal"),
      local: new Panel(this, "local"),
      remote: new Panel(this, "remote"),
    };
  }

  pane(side: Side): Pane {
    return side === "local" ? this.local : this.remote;
  }

  async connect() {
    this.status = "connecting";
    this.error = null;
    if (!this.local.listing) void this.local.load(this.local.path);
    let secret: string | null = null;
    let remember = false;
    while (!this.#disposed) {
      try {
        const session = await api.connect(this.profile.id, secret, remember);
        if (this.#disposed) return void api.disconnect(session);
        this.sessions.add(session);
        this.session = session;
        this.status = "ready";
        void this.remote.load(this.remote.path);
        return;
      } catch (caught) {
        const error = asError(caught);
        const answer = await this.#recover(error);
        if (!answer) {
          this.error = error;
          this.status = "failed";
          return;
        }
        secret = answer.secret ?? secret;
        remember = answer.remember ?? remember;
      }
    }
  }

  /** Asks the user for what is missing. `null` means that there is no way on. */
  async #recover(error: AppError): Promise<{ secret?: string; remember?: boolean } | null> {
    if (this.#disposed) return null;
    const { hostKey } = error;
    if (error.code === "hostKeyUnknown" && hostKey) {
      if (!(await dialogs.ask({ kind: "hostKey", hostKey }))) return null;
      try {
        await api.trustHost(hostKey);
        return {};
      } catch (caught) {
        reportError(caught);
        return null;
      }
    }
    if (error.code === "hostKeyChanged" && hostKey) {
      await dialogs.ask({
        kind: "message",
        title: t("hostKeyChanged.title"),
        body: t("hostKeyChanged.body", { host: hostKey.host }),
        hostKey,
        help: t("hostKeyChanged.help", { path: app.settings.connection.knownHostsPath }),
      });
      return null;
    }
    if (error.secret) {
      const answer = await dialogs.ask({
        kind: "secret",
        title: t(`secret.${error.secret}`, { name: this.profile.name }),
        rejected: error.code === "secretRejected",
      });
      return answer && { secret: answer.text, remember: answer.remember };
    }
    return null;
  }

  /** Called when the shell ends or the connection drops. */
  closed() {
    const { session } = this;
    this.session = null;
    this.shellDirectory = null;
    this.status = "closed";
    if (session) void api.disconnect(session);
  }

  dispose() {
    this.#disposed = true;
    if (this.session) void api.disconnect(this.session);
  }
}

export interface FormTab {
  readonly kind: "form";
  readonly id: string;
  readonly profile: Profile | null;
}

export interface SettingsTab {
  readonly kind: "settings";
  readonly id: "settings";
}

export type Tab = SessionTab | FormTab | SettingsTab;

class App {
  settings = $state() as Settings;
  profiles = $state.raw<Profile[]>([]);
  roots = $state.raw<string[]>([]);
  version = $state("");
  executable = $state("");
  agentLog = $state("");
  dragOut = $state(false);
  /** Whether the system can list programs and ask for one. */
  openWith = $state(false);
  /** Whether there are updates for this system. */
  updates = $state(false);
  tabs = $state.raw<Tab[]>([]);
  activeId = $state<string | null>(null);
  transfers = new SvelteMap<string, Transfer>();

  active = $derived(this.tabs.find((tab) => tab.id === this.activeId));
  sessions = $derived(this.tabs.filter((tab) => tab instanceof SessionTab));

  #saveTimer: ReturnType<typeof setTimeout> | undefined;

  async start() {
    const data = await api.bootstrap();
    this.settings = data.settings;
    this.profiles = data.profiles;
    this.roots = data.localRoots;
    this.version = data.version;
    this.executable = data.executable;
    this.agentLog = data.agentLog;
    this.dragOut = data.dragOut;
    this.openWith = data.openWith;
    this.updates = data.updates;
    setLanguage(data.settings.general.language);
    await api.onAgentRequest((question) => void this.#decide(question));
    await api.onAgentRequestEnded((id) => dialogs.withdraw(id));
    await api.onDragOutFailed(reportError);
    await api.onEditNotice((notice) => void this.#explain(notice));
    await api.onTransfer((transfer) => this.#track(transfer));
    if (data.updates && data.settings.updates.checkAutomatically) {
      void updates.check({ quiet: true });
    }
  }

  async #explain({ id, kind, name, server }: EditNotice) {
    if (kind === "waiting") {
      const title = t("edit.waiting.title", { name });
      return void dialogs.ask({ kind: "message", title, body: t("edit.waiting.body", { server }) });
    }
    const answer = await dialogs.ask({
      kind: "confirm",
      title: t("edit.conflict.title", { name }),
      body: t("edit.conflict.body", { server }),
      confirm: t("edit.conflict.replace"),
      danger: true,
    });
    api.answerEdit(id, answer !== null).catch(reportError);
  }

  async #decide(question: AgentQuestion) {
    const answer = await dialogs.ask({ kind: "agent", question });
    try {
      if (answer?.action === "alternative") await this.#alwaysAllow(question);
      await api.answerAgent(question.id, answer !== null);
    } catch (error) {
      reportError(error);
    }
  }

  /** Remembers the command of a question for its server. */
  async #alwaysAllow({ profile: id, request }: AgentQuestion) {
    const profile = this.profiles.find((candidate) => candidate.id === id);
    if (!profile || request.action !== "runCommand") return;
    const agentCommands = [...profile.agentCommands, request.command];
    this.updateProfiles(await api.saveProfile({ ...profile, agentCommands }));
  }

  #track(transfer: Transfer) {
    const before = this.transfers.get(transfer.id);
    if (transfer.state === "cancelled") this.transfers.delete(transfer.id);
    else this.transfers.set(transfer.id, transfer);
    if (transfer.state === "completed" && before?.state !== "completed") {
      const upload = transfer.direction === "upload";
      for (const tab of this.sessions) {
        // Every session shows this computer, but only one that server.
        if (upload && !tab.sessions.has(transfer.session)) continue;
        const pane = tab.pane(upload ? "remote" : "local");
        if (pane.listing?.path === transfer.destination) pane.refreshSoon();
      }
    }
  }

  tabOf(session: string): SessionTab | undefined {
    return this.sessions.find((tab) => tab.sessions.has(session));
  }

  open(tab: Tab) {
    this.tabs = [...this.tabs, tab];
    this.activeId = tab.id;
  }

  openSession(profile: Profile) {
    const tab = new SessionTab(profile);
    tab.area.root = firstLayout(tab, this.settings.appearance);
    this.open(tab);
    void tab.connect();
  }

  openForm(profile: Profile | null) {
    const existing = this.tabs.find(
      (tab) => tab.kind === "form" && tab.profile?.id === profile?.id,
    );
    if (existing) this.activeId = existing.id;
    else this.open({ kind: "form", id: crypto.randomUUID(), profile });
  }

  openSettings() {
    if (this.tabs.some((tab) => tab.kind === "settings")) this.activeId = "settings";
    else this.open({ kind: "settings", id: "settings" });
  }

  /** Moves a tab to a place among the others. */
  placeTab(tab: Tab, index: number) {
    if (this.tabs.indexOf(tab) === index) return;
    this.tabs = this.tabs.filter((other) => other !== tab).toSpliced(index, 0, tab);
  }

  /** Undoes moving tabs. Some may have been opened or closed meanwhile. */
  restoreOrder(before: readonly Tab[]) {
    const place = (tab: Tab) => (before.includes(tab) ? before.indexOf(tab) : before.length);
    this.tabs = this.tabs.toSorted((a, b) => place(a) - place(b));
  }

  close(tab: Tab) {
    if (tab instanceof SessionTab) {
      forget(tab);
      tab.dispose();
    }
    const index = this.tabs.indexOf(tab);
    this.tabs = this.tabs.filter((other) => other !== tab);
    if (this.activeId === tab.id) {
      this.activeId = (this.tabs[index] ?? this.tabs[index - 1])?.id ?? null;
    }
  }

  updateProfiles(profiles: Profile[]) {
    this.profiles = profiles;
    for (const tab of this.sessions) {
      tab.profile = profiles.find((profile) => profile.id === tab.profile.id) ?? tab.profile;
    }
  }

  async saveSettings() {
    setLanguage(this.settings.general.language);
    await api.saveSettings($state.snapshot(this.settings));
  }

  /** Saves after a burst of small changes, such as dragging a divider. */
  saveSettingsSoon() {
    clearTimeout(this.#saveTimer);
    this.#saveTimer = setTimeout(() => this.saveSettings().catch(reportError), SAVE_DELAY_MS);
  }
}

export const app = new App();

export interface Source {
  path: string;
  name: string;
}

/** Selected entries of a pane, as transfer sources. */
export function selectedSources(pane: Pane): Source[] {
  const { listing, selection } = pane;
  if (!listing) return [];
  return listing.entries
    .filter((entry) => selection.names.has(entry.name) && entry.kind !== "other")
    .map(({ name }) => ({ name, path: joinPath(listing.path, name) }));
}

/**
 * Copies files to a panel, asking first if that would replace any. They come
 * from another panel, or from another program.
 */
export async function transfer(from: Panel | null, to: Panel, sources: Source[]) {
  const direction: Direction = to.kind === "remote" ? "upload" : "download";
  const session = (direction === "upload" ? to : from)?.tab.session;
  const target = to.pane;
  if (!session || !target?.listing || sources.length === 0) return;
  const destination = target.listing.path;
  const existing = new Set(target.listing.entries.map((entry) => entry.name));
  const conflicts = sources.filter((source) => existing.has(source.name));
  let accepted = sources;
  let overwrite = false;
  if (conflicts.length > 0) {
    const answer = await dialogs.ask({
      kind: "confirm",
      title: tn("conflict.title", conflicts.length, { name: conflicts[0]?.name ?? "" }),
      body: t("conflict.body", { path: destination }),
      confirm: t("conflict.replace"),
      ...(conflicts.length < sources.length && { alternative: t("conflict.skip") }),
    });
    if (!answer) return;
    overwrite = answer.action === "confirm";
    if (!overwrite) accepted = sources.filter((source) => !existing.has(source.name));
  }
  try {
    await api.addTransfers(
      session,
      accepted.map(({ path }) => ({ direction, source: path, destination, overwrite })),
    );
  } catch (error) {
    reportError(error);
  }
}
