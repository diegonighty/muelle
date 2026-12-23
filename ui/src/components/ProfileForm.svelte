<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { type AgentAccess, type Auth, type Profile, api } from "../lib/api";
  import { dialogs, reportError } from "../lib/dialogs.svelte";
  import { revealHidden } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import { type FormTab, app } from "../lib/state.svelte";
  import { slidingPill } from "../lib/motion";
  import Icon from "./Icon.svelte";

  let { tab }: { tab: FormTab } = $props();

  // The form is recreated for each tab, so the initial value is all it needs.
  // svelte-ignore state_referenced_locally
  const original = tab.profile;
  const form = $state({
    name: original?.name ?? "",
    group: original?.group ?? "",
    host: original?.host ?? "",
    port: original?.port ?? app.settings.connection.defaultPort,
    username: original?.username ?? "",
    method: original?.auth.method ?? ("key" as Auth["method"]),
    keyPath: original?.auth.method === "key" ? original.auth.path : "",
    localDirectory: original?.localDirectory ?? "",
    remoteDirectory: original?.remoteDirectory ?? "",
    agentAccess: original?.agentAccess ?? ("off" as AgentAccess),
    agentCommands: [...(original?.agentCommands ?? [])],
    agentFollowsTerminal: original?.agentFollowsTerminal ?? false,
  });
  const groups = $derived([...new Set(app.profiles.map((profile) => profile.group))].sort());
  const accesses = ["off", "ask", "lowRisk", "always"] as const;
  const methods = ["key", "password", "agent", "none"] as const;

  function toProfile(): Profile {
    const host = form.host.trim();
    return {
      id: original?.id ?? crypto.randomUUID(),
      name: form.name.trim() || host,
      group: form.group.trim(),
      host,
      port: form.port,
      username: form.username.trim(),
      auth:
        form.method === "key"
          ? { method: "key", path: form.keyPath.trim() }
          : { method: form.method },
      localDirectory: form.localDirectory.trim() || null,
      remoteDirectory: form.remoteDirectory.trim() || null,
      agentAccess: form.agentAccess,
      agentCommands: $state.snapshot(form.agentCommands),
      // Allowing agents again must not bring this back unnoticed.
      agentFollowsTerminal: form.agentAccess !== "off" && form.agentFollowsTerminal,
    };
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    const shouldConnect = (event.submitter as HTMLButtonElement | null)?.value === "connect";
    const profile = toProfile();
    try {
      app.updateProfiles(await api.saveProfile(profile));
      app.close(tab);
      if (shouldConnect) app.openSession(profile);
    } catch (error) {
      reportError(error);
    }
  }

  async function browse(directory: boolean): Promise<string | null> {
    try {
      return await open({ directory });
    } catch (error) {
      reportError(error);
      return null;
    }
  }

  async function remove(profile: Profile) {
    const answer = await dialogs.ask({
      kind: "confirm",
      title: t("form.deleteTitle", { name: profile.name }),
      body: t("form.deleteBody"),
      confirm: t("form.delete"),
      danger: true,
    });
    if (!answer) return;
    try {
      app.updateProfiles(await api.deleteProfile(profile.id));
      app.close(tab);
    } catch (error) {
      reportError(error);
    }
  }
</script>

<div class="scroll enter">
  <form onsubmit={submit}>
    <h1>{t(original ? "form.editTitle" : "form.newTitle")}</h1>

    <label class="host">
      {t("form.host")}
      <input
        class="input mono"
        bind:value={form.host}
        required
        spellcheck="false"
        {@attach (input) => input.focus()}
      />
    </label>
    <label class="port">
      {t("form.port")}
      <input class="input mono" type="number" min="1" max="65535" bind:value={form.port} required />
    </label>
    <label class="user">
      {t("form.username")}
      <input class="input mono" bind:value={form.username} required spellcheck="false" />
    </label>

    <label class="name">
      <span>{t("form.name")} <small>({t("form.optional")})</small></span>
      <input class="input" bind:value={form.name} placeholder={form.host} />
    </label>
    <label class="group">
      <span>{t("form.group")} <small>({t("form.optional")})</small></span>
      <input class="input" bind:value={form.group} list="groups" />
      <datalist id="groups">
        {#each groups as group (group)}<option value={group}></option>{/each}
      </datalist>
    </label>

    <fieldset>
      <legend>{t("form.auth")}</legend>
      <div class="segmented" {@attach slidingPill}>
        {#each methods as method (method)}
          <button
            type="button"
            aria-pressed={form.method === method}
            onclick={() => (form.method = method)}
          >
            {t(`form.auth.${method}`)}
          </button>
        {/each}
      </div>
      {#if form.method === "key"}
        <label class="key">
          {t("form.keyPath")}
          <span class="with-button">
            <input class="input mono" bind:value={form.keyPath} required spellcheck="false" />
            <button
              type="button"
              class="button"
              onclick={async () => (form.keyPath = (await browse(false)) ?? form.keyPath)}
            >
              {t("form.browse")}
            </button>
          </span>
        </label>
      {:else}
        <p class="muted">
          {t(`form.auth.${form.method}Hint`)}
        </p>
      {/if}
    </fieldset>

    <label class="half">
      <span class="local">
        <Icon name="computer" />{t("form.localDirectory")} <small>({t("form.optional")})</small>
      </span>
      <span class="with-button">
        <input class="input mono" bind:value={form.localDirectory} spellcheck="false" />
        <button
          type="button"
          class="button"
          onclick={async () => (form.localDirectory = (await browse(true)) ?? form.localDirectory)}
        >
          {t("form.browse")}
        </button>
      </span>
    </label>
    <label class="half">
      <span class="remote">
        <Icon name="server" />{t("form.remoteDirectory")} <small>({t("form.optional")})</small>
      </span>
      <input class="input mono" bind:value={form.remoteDirectory} spellcheck="false" />
    </label>

    <fieldset>
      <legend>{t("form.agentAccess")}</legend>
      <div class="segmented" {@attach slidingPill}>
        {#each accesses as access (access)}
          <button
            type="button"
            aria-pressed={form.agentAccess === access}
            onclick={() => (form.agentAccess = access)}
          >
            {t(`form.agentAccess.${access}`)}
          </button>
        {/each}
      </div>
      <p class={form.agentAccess === "always" ? "warning" : "muted"}>
        {t(`form.agentAccess.${form.agentAccess}Hint`)}
        {#if form.agentAccess !== "off" && !app.settings.agent.enabled}
          {t("form.agentAccess.disabled")}
        {/if}
      </p>
      {#if form.agentAccess !== "off"}
        <div class="danger-zone">
          <label class="check">
            <input
              type="checkbox"
              aria-describedby="follows-terminal"
              bind:checked={form.agentFollowsTerminal}
            />
            <Icon name="warning" />{t("form.agentFollowsTerminal")}
          </label>
          <p id="follows-terminal" class={form.agentFollowsTerminal ? "warning" : "muted"}>
            {t("form.agentFollowsTerminal.hint")}
            {#if form.agentFollowsTerminal && form.agentAccess === "always"}
              <strong>{t("form.agentFollowsTerminal.always")}</strong>
            {/if}
          </p>
        </div>
      {/if}
      {#if form.agentCommands.length > 0 && form.agentAccess !== "off"}
        <div>
          <p>{t("form.agentCommands")}</p>
          <ul>
            {#each form.agentCommands as command, index (index)}
              <li>
                <code>{revealHidden(command)}</code>
                <button
                  type="button"
                  class="icon-button"
                  aria-label={t("form.agentCommands.remove", { command })}
                  onclick={() => form.agentCommands.splice(index, 1)}
                >
                  <Icon name="close" />
                </button>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    </fieldset>

    <div class="actions">
      <button class="button primary" value="connect">{t("form.connect")}</button>
      <button class="button" value="save">{t("form.save")}</button>
      {#if original}
        <span class="grow"></span>
        <button type="button" class="button delete" onclick={() => remove(original)}>
          {t("form.delete")}
        </button>
      {/if}
    </div>
  </form>
</div>

<style>
  .scroll {
    flex: 1;
    overflow-y: auto;
  }

  form {
    display: grid;
    grid-template-columns: repeat(6, 1fr);
    gap: 18px 14px;
    max-width: 780px;
    padding: 36px 48px;
  }

  h1 {
    grid-column: 1 / -1;
    margin-bottom: 4px;
    font-size: 20px;
    font-weight: 600;
  }

  label {
    display: grid;
    align-content: start;
    gap: 6px;
    font-weight: 600;
  }

  label .input {
    font-weight: 400;
  }

  small {
    color: var(--muted);
    font-size: 12px;
    font-weight: 400;
  }

  .host,
  .half,
  .name,
  .group {
    grid-column: span 3;
  }

  .port {
    grid-column: span 1;
  }

  .user {
    grid-column: span 2;
  }

  fieldset {
    display: grid;
    grid-column: 1 / -1;
    gap: 12px;
    padding: 0;
    border: 0;
  }

  legend {
    padding: 0 0 6px;
    font-weight: 600;
  }

  .segmented button {
    padding: 6px 14px;
  }

  .with-button {
    display: flex;
    gap: 6px;
  }

  .local,
  .remote {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .local :global(svg) {
    color: var(--local);
  }

  .remote :global(svg) {
    color: var(--remote);
  }

  .danger-zone {
    display: grid;
    gap: 6px;
    padding: 12px 14px;
    border: 1px solid var(--danger);
    border-radius: var(--radius);
  }

  .check {
    display: flex;
    align-items: center;
    gap: 9px;
  }

  .check :global(svg) {
    flex: none;
    color: var(--danger);
  }

  .warning {
    color: var(--danger);
  }

  ul {
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  code {
    font: 12.5px/1.6 var(--font-mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .actions {
    display: flex;
    grid-column: 1 / -1;
    gap: 10px;
    margin-top: 8px;
  }

  .delete {
    background: none;
    color: var(--danger);
  }
</style>
