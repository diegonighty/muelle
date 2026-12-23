<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { api } from "../lib/api";
  import { dialogs, reportError } from "../lib/dialogs.svelte";
  import { languageName, languages, t } from "../lib/i18n.svelte";
  import { type SettingsTab, app } from "../lib/state.svelte";
  import { updates } from "../lib/updates.svelte";
  import { THEMES } from "../lib/themes";

  let { tab: _tab }: { tab: SettingsTab } = $props();

  // Edited apart, so that nothing changes until it is saved.
  const draft = $state($state.snapshot(app.settings));
  let saved = $state(false);

  const quoted = $derived(app.executable.includes(" ") ? `"${app.executable}"` : app.executable);
  const setup = $derived(`claude mcp add --scope user muelle -- ${quoted} mcp`);

  async function chooseEditor() {
    try {
      let editor: string | null = null;
      let browse = !app.openWith;
      if (app.openWith) {
        const answer = await dialogs.ask({
          kind: "program",
          title: t("programs.title"),
          programs: await api.listEditors(),
          selected: draft.editing.editor ?? "",
        });
        if (!answer) return;
        browse = answer.action === "alternative";
        editor = answer.text || null;
      }
      if (browse) {
        editor = await open({ multiple: false, directory: false });
        if (!editor) return;
      }
      draft.editing.editor = editor;
      saved = false;
    } catch (error) {
      reportError(error);
    }
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    const next = $state.snapshot(draft);
    // The window arrangement may have changed while this form was open.
    const { view, layout, splitRatio, arrangement } = app.settings.appearance;
    Object.assign(next.appearance, { view, layout, splitRatio, arrangement });
    try {
      await api.saveSettings(next);
      app.settings = next;
      await app.saveSettings();
      saved = true;
    } catch (error) {
      reportError(error);
    }
  }
</script>

<div class="scroll enter">
  <form onsubmit={submit} oninput={() => (saved = false)}>
    <h1>{t("settings.title")}</h1>

    <label>
      {t("settings.language")}
      <select class="input" bind:value={draft.general.language}>
        <option value="auto">{t("settings.language.auto")}</option>
        {#each languages as tag (tag)}<option value={tag}>{languageName(tag)}</option>{/each}
      </select>
    </label>
    <label>
      {t("settings.theme")}
      <select class="input" bind:value={draft.appearance.theme}>
        {#each THEMES as theme (theme)}
          <option value={theme}>{t(`settings.theme.${theme}`)}</option>
        {/each}
      </select>
    </label>
    <label>
      {t("settings.fontFamily")}
      <input class="input" bind:value={draft.terminal.fontFamily} required />
    </label>
    <label>
      {t("settings.fontSize")}
      <input
        class="input short"
        type="number"
        min="6"
        max="72"
        bind:value={draft.terminal.fontSize}
        required
      />
    </label>
    <label>
      {t("settings.scrollback")}
      <input
        class="input short"
        type="number"
        min="0"
        max="1000000"
        bind:value={draft.terminal.scrollback}
        required
      />
    </label>
    <label>
      {t("settings.parallelJobs")}
      <input
        class="input short"
        type="number"
        min="1"
        max="16"
        bind:value={draft.transfers.parallelJobs}
        required
      />
      <small class="muted">{t("settings.parallelJobsHint")}</small>
    </label>
    <label>
      {t("settings.knownHosts")}
      <input class="input mono" bind:value={draft.connection.knownHostsPath} required />
    </label>

    <label>
      {t("settings.editor")}
      <span class="with-button">
        <input
          class="input mono"
          placeholder={t("settings.editor.system")}
          bind:value={
            () => draft.editing.editor ?? "", (value) => (draft.editing.editor = value.trim() || null)
          }
          spellcheck="false"
        />
        <button type="button" class="button" onclick={chooseEditor}>{t("settings.editor.choose")}</button>
      </span>
      <small class="muted">{t("settings.editor.hint")}</small>
    </label>

    <label class="check">
      <input type="checkbox" bind:checked={draft.general.showHidden} />
      {t("settings.showHidden")}
    </label>
    <label class="check">
      <input type="checkbox" bind:checked={draft.general.confirmDelete} />
      {t("settings.confirmDelete")}
    </label>
    <label class="check">
      <input type="checkbox" bind:checked={draft.transfers.preserveTimes} />
      {t("settings.preserveTimes")}
    </label>

    {#if app.updates}
      <label class="check">
        <input type="checkbox" bind:checked={draft.updates.checkAutomatically} />
        {t("settings.updates")}
      </label>
    {/if}

    <fieldset>
      <legend>{t("settings.agents")}</legend>
      <label class="check">
        <input type="checkbox" bind:checked={draft.agent.enabled} />
        {t("settings.agents.enabled")}
      </label>
      <small class="muted">{t("settings.agents.hint")}</small>
      {#if draft.agent.enabled}
        <label>
          {t("settings.agents.setup")}
          <span class="with-button">
            <input class="input mono" value={setup} readonly />
            <button
              type="button"
              class="button"
              onclick={() => navigator.clipboard.writeText(setup).catch(reportError)}
            >
              {t("settings.agents.copy")}
            </button>
          </span>
        </label>
        <small class="muted path">{t("settings.agents.log", { path: app.agentLog })}</small>
      {/if}
    </fieldset>

    <div class="actions">
      <button class="button primary">{t("settings.save")}</button>
      <span role="status">{saved ? t("settings.saved") : ""}</span>
    </div>
    <div class="version">
      <span class="muted">{t("settings.version", { version: app.version })}</span>
      {#if app.updates}
        <button
          type="button"
          class="button"
          disabled={updates.status === "checking" || updates.status === "installing"}
          onclick={() => (updates.version ? updates.install() : updates.check({ quiet: false }))}
        >
          {updates.version
            ? t("update.title", { version: updates.version })
            : t(updates.status === "checking" ? "update.checking" : "update.check")}
        </button>
        <span role="status">{updates.status === "current" ? t("update.current") : ""}</span>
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
    gap: 16px;
    max-width: 520px;
    padding: 36px 48px;
  }

  h1 {
    font-size: 20px;
    font-weight: 600;
  }

  label {
    display: grid;
    gap: 6px;
    font-weight: 600;
  }

  label .input,
  small {
    font-weight: 400;
  }

  .short {
    width: 120px;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 9px;
    font-weight: 400;
  }

  fieldset {
    display: grid;
    gap: 10px;
    padding: 16px 0 0;
    border: 0;
    border-top: 1px solid var(--line);
  }

  legend {
    float: left;
    font-size: 15px;
    font-weight: 600;
  }

  .with-button {
    display: flex;
    gap: 6px;
  }

  .path {
    overflow-wrap: anywhere;
    user-select: text;
  }

  .actions,
  .version {
    display: flex;
    align-items: center;
    gap: 12px;
  }
</style>
