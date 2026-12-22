<script lang="ts">
  import type { Profile } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import { SessionTab, app } from "../lib/state.svelte";
  import { updates } from "../lib/updates.svelte";
  import Icon from "./Icon.svelte";

  let query = $state("");

  const groups = $derived.by(() => {
    const wanted = query.trim().toLocaleLowerCase();
    const matches = app.profiles.filter((profile) =>
      [profile.name, profile.host, profile.username, profile.group].some((text) =>
        text.toLocaleLowerCase().includes(wanted),
      ),
    );
    const byGroup = Map.groupBy(matches, (profile) => profile.group);
    return [...byGroup].sort(([a], [b]) => a.localeCompare(b));
  });
  const connected = $derived(
    new Set(app.sessions.filter((tab) => tab.status === "ready").map((tab) => tab.profile.id)),
  );

  function open(profile: Profile) {
    const existing = app.sessions.find((tab) => tab.profile.id === profile.id);
    if (existing) app.activeId = existing.id;
    else app.openSession(profile);
  }
</script>

<aside aria-label={t("servers.label")}>
  <label class="search">
    <Icon name="search" />
    <input type="search" bind:value={query} placeholder={t("servers.search")} />
  </label>

  <div class="servers">
    {#each groups as [group, profiles] (group)}
      <h2>{group || t("servers.ungrouped")}</h2>
      <ul>
        {#each profiles as profile (profile.id)}
          {const online = $derived(connected.has(profile.id))}
          {const current = $derived(
            app.active instanceof SessionTab && app.active.profile.id === profile.id,
          )}
          <li class={{ current }}>
            <button class="server" onclick={() => open(profile)}>
              <span
                class={["dot", { online }]}
                role="img"
                aria-label={t(online ? "servers.connected" : "servers.disconnected")}
              ></span>
              <span class="text">
                <span class="ellipsis">{profile.name}</span>
                <small class="ellipsis">{profile.username}@{profile.host}</small>
              </span>
            </button>
            <button
              class="icon-button edit"
              aria-label="{t('servers.edit')} {profile.name}"
              title={t("servers.edit")}
              onclick={() => app.openForm(profile)}
            >
              <Icon name="edit" />
            </button>
          </li>
        {/each}
      </ul>
    {:else}
      {#if query}<p class="muted">{t("servers.noMatch", { query })}</p>{/if}
    {/each}
  </div>

  {#if updates.version}
    <button
      class="update enter"
      disabled={updates.status === "installing"}
      onclick={() => updates.install()}
    >
      {#if updates.status === "installing"}
        <span>{t("update.downloading", { percent: Math.round(updates.progress * 100) })}</span>
        <span class="bar" style:transform="scaleX({updates.progress})"></span>
      {:else}
        <span>{t("update.available", { version: updates.version })}</span>
        <strong>{t("update.install")}</strong>
      {/if}
    </button>
  {/if}

  <div class="actions">
    <button class="button grow" onclick={() => app.openForm(null)}>
      <Icon name="plus" />{t("tabs.new")}
    </button>
    <button
      class="button square"
      aria-label={t("settings.title")}
      title={t("settings.title")}
      onclick={() => app.openSettings()}
    >
      <Icon name="settings" />
    </button>
  </div>
</aside>

<style>
  aside {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-height: 0;
    padding: 10px 8px;
    border-right: 1px solid var(--line);
  }

  .search {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 0 9px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--field);
    color: var(--muted);
  }

  .search:focus-within {
    border-color: var(--remote);
  }

  .search input {
    width: 100%;
    padding: 6px 0;
    border: 0;
    outline: 0;
    background: none;
    color: var(--text);
  }

  .servers {
    flex: 1;
    overflow-y: auto;
  }

  h2 {
    padding: 12px 8px 4px;
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
  }

  ul {
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    border-radius: var(--radius);
    transition: background-color var(--quick);
  }

  li:hover {
    background: var(--hover);
  }

  li.current {
    background: var(--raised);
  }

  .server {
    flex: 1;
    justify-content: flex-start;
    gap: 10px;
    min-width: 0;
    padding: 6px 8px;
    text-align: left;
  }

  .server:hover:not(:disabled) {
    background: none;
  }

  .text {
    display: grid;
    min-width: 0;
  }

  small {
    color: var(--muted);
    font-size: 11.5px;
  }

  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    border: 1.5px solid var(--muted);
    border-radius: 50%;
    transition:
      background-color 240ms,
      border-color 240ms;
  }

  .dot.online {
    border-color: var(--success);
    background: var(--success);
  }

  .edit {
    margin-right: 4px;
    opacity: 0;
  }

  li:hover .edit,
  .edit:focus-visible {
    opacity: 1;
  }

  p {
    padding: 12px 8px;
  }

  .update {
    position: relative;
    justify-content: space-between;
    padding: 8px 10px;
    overflow: hidden;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    text-align: left;
  }

  /* It shows the progress, so it has to stay legible. */
  .update:disabled {
    opacity: 1;
  }

  .update strong {
    color: var(--remote);
    font-weight: 600;
  }

  .bar {
    position: absolute;
    inset: auto 0 0;
    height: 2px;
    background: var(--remote);
    transform-origin: left;
    transition: transform var(--quick);
  }

  .actions {
    display: flex;
    gap: 6px;
  }

  .square {
    padding: 8px;
  }
</style>
