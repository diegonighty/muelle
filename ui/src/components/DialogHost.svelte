<script lang="ts">
  import { type Answer, dialogs } from "../lib/dialogs.svelte";
  import { revealHidden } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import { linger } from "../lib/motion";
  import type { HostKey, Program } from "../lib/api";
  import type { View } from "../lib/views.svelte";
  import Icon from "./Icon.svelte";

  /** Longer than the exit in the styles below. */
  const EXIT_MS = 160;
  /** A question of an agent may appear under the pointer, in the middle of a click. */
  const ARM_MS = 400;

  let { view }: { view: View } = $props();
  let element = $state<HTMLDialogElement>();
  let armed = $state(true);
  let text = $state("");
  let remember = $state(false);
  const pending = $derived(dialogs.currentIn(view));
  const dialog = $derived(pending?.dialog);

  $effect(() => {
    if (!pending) return;
    text = pending.dialog.kind === "prompt" ? pending.dialog.value : "";
    remember = false;
    element?.showModal();
    armed = pending.dialog.kind !== "agent";
    if (armed) return;
    const timer = setTimeout(() => (armed = true), ARM_MS);
    return () => clearTimeout(timer);
  });

  function finish(answer: Answer | null) {
    // Do not keep a password around longer than needed.
    text = "";
    element?.close();
    dialogs.answer(answer);
  }

  /** Selects a file name without its extension, ready to be typed over. */
  function selectStem(input: HTMLInputElement) {
    // The text arrives after the field, when the dialog has been set up.
    view.window.requestAnimationFrame(() => {
      const dot = input.value.lastIndexOf(".");
      input.focus();
      input.setSelectionRange(0, dot > 0 ? dot : input.value.length);
    });
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    const { value } = event.submitter as HTMLButtonElement;
    finish({ action: value === "alternative" ? "alternative" : "confirm", text, remember });
  }
</script>

{#snippet fingerprint(key: HostKey)}
  <dl>
    <dt class="muted">{key.algorithm}</dt>
    <dd>{key.fingerprint}</dd>
  </dl>
{/snippet}

{#snippet choice(program: Program, selected: string)}
  <button
    type="button"
    class="program"
    aria-pressed={program.path === selected}
    title={program.path}
    onclick={() => finish({ action: "confirm", text: program.path, remember })}
  >
    {#if program.icon}<img src={program.icon} alt="" />{:else}<Icon name="edit" />{/if}
    <span class="ellipsis">{program.name}</span>
  </button>
{/snippet}

{#if pending && dialog}
  {#key pending.id}
    <dialog
      bind:this={element}
      aria-labelledby="dialog-title"
      out:linger={{ duration: EXIT_MS }}
      onoutrostart={(event) => event.currentTarget.close()}
      oncancel={(event) => {
        event.preventDefault();
        finish(null);
      }}
    >
      <form onsubmit={submit}>
        {#if dialog.kind === "hostKey"}
          <h2 id="dialog-title">{t("hostKey.title")}</h2>
          <p>{t("hostKey.body", { host: dialog.hostKey.host })}</p>
          {@render fingerprint(dialog.hostKey)}
        {:else if dialog.kind === "agent"}
          {const { server, request, account } = $derived(dialog.question)}
          <h2 id="dialog-title">{t(`agent.${request.action}`, { server })}</h2>
          <!-- Focused instead of a button: this may appear while the user types,
               and a stray key must not answer. -->
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <pre tabindex="0" {@attach (element) => element.focus()}>{revealHidden(
              request.action === "runCommand"
                ? request.command
                : `${request.source}\n→ ${request.destination}`,
            )}</pre>
          {#if request.action !== "runCommand" && request.overwrite}
            <p>{t("agent.overwrite")}</p>
          {/if}
          {#if account}
            <p class="rejected"><Icon name="warning" />{t("agent.account", { account })}</p>
          {/if}
          <p class="muted">{t("agent.hint")}</p>
        {:else}
          <h2 id="dialog-title">{dialog.title}</h2>
        {/if}

        {#if dialog.kind === "confirm"}
          <p>{dialog.body}</p>
        {:else if dialog.kind === "message"}
          <p>{dialog.body}</p>
          {#if dialog.hostKey}{@render fingerprint(dialog.hostKey)}{/if}
          {#if dialog.help}<p>{dialog.help}</p>{/if}
        {:else if dialog.kind === "prompt"}
          <label>
            {dialog.label}
            <input
              class="input"
              bind:value={text}
              required
              spellcheck="false"
              {@attach selectStem}
            />
          </label>
        {:else if dialog.kind === "program"}
          {const suggested = $derived(dialog.programs.filter((program) => program.recommended))}
          {const others = $derived(dialog.programs.filter((program) => !program.recommended))}
          <div class="programs">
            <h3>{t("programs.suggested")}</h3>
            {@render choice(
              { name: t("settings.editor.system"), path: "", recommended: true, icon: null },
              dialog.selected,
            )}
            {#each suggested as program (program.path)}
              {@render choice(program, dialog.selected)}
            {/each}
            {#if others.length > 0}<h3>{t("programs.more")}</h3>{/if}
            {#each others as program (program.path)}
              {@render choice(program, dialog.selected)}
            {/each}
          </div>
        {:else if dialog.kind === "secret"}
          {#if dialog.rejected}
            <p class="rejected"><Icon name="warning" />{t("secret.rejected")}</p>
          {/if}
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="input"
            type="password"
            aria-labelledby="dialog-title"
            autocomplete="off"
            bind:value={text}
            required
            autofocus
          />
          <label class="check">
            <input type="checkbox" bind:checked={remember} />{t("secret.remember")}
          </label>
        {/if}

        <div class={["actions", { armed }]}>
          <button type="button" class="button" onclick={() => finish(null)}>
            {dialog.kind === "agent"
              ? t("agent.deny")
              : t(dialog.kind === "message" ? "dialog.close" : "dialog.cancel")}
          </button>
          {#if dialog.kind === "confirm" && dialog.alternative}
            <button class="button" value="alternative">{dialog.alternative}</button>
          {/if}
          {#if dialog.kind === "agent" && dialog.question.request.action === "runCommand"}
            <button class="button" value="alternative">{t("agent.always")}</button>
          {/if}
          {#if dialog.kind === "program"}
            <button class="button" value="alternative">{t("programs.browse")}</button>
          {:else if dialog.kind !== "message"}
            <button
              class="button {dialog.kind === 'confirm' && dialog.danger ? 'danger' : 'primary'}"
              value="confirm"
            >
              {#if dialog.kind === "hostKey"}{t("hostKey.trust")}
              {:else if dialog.kind === "agent"}{t("agent.allow")}
              {:else if dialog.kind === "secret"}{t("form.connect")}
              {:else}{dialog.confirm}{/if}
            </button>
          {/if}
        </div>
      </form>
    </dialog>
  {/key}
{/if}

<style>
  dialog {
    width: min(480px, 90vw);
    margin: auto;
    padding: 22px 24px;
    border: 1px solid var(--line-strong);
    border-radius: 12px;
    background: var(--field);
    color: var(--text);
    box-shadow: var(--shadow);
    opacity: 0;
    transform: scale(0.96);
    transition:
      opacity 140ms,
      transform 220ms var(--ease),
      display 140ms allow-discrete,
      overlay 140ms allow-discrete;
  }

  dialog[open] {
    opacity: 1;
    transform: none;
  }

  dialog::backdrop {
    background: #000000a6;
    opacity: 0;
    transition:
      opacity 140ms,
      display 140ms allow-discrete,
      overlay 140ms allow-discrete;
  }

  dialog[open]::backdrop {
    opacity: 1;
  }

  @starting-style {
    dialog[open] {
      opacity: 0;
      transform: scale(0.96);
    }

    dialog[open]::backdrop {
      opacity: 0;
    }
  }

  form {
    display: grid;
    gap: 14px;
  }

  h2 {
    overflow-wrap: anywhere;
    font-size: 16px;
    font-weight: 600;
  }

  p {
    overflow-wrap: anywhere;
    line-height: 1.5;
    user-select: text;
  }

  pre {
    max-height: 40vh;
    overflow: auto;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    font: 12.5px/1.6 var(--font-mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }

  dl {
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    font: 12.5px/1.6 var(--font-mono);
    user-select: text;
  }

  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }

  label {
    display: grid;
    gap: 6px;
  }

  .programs {
    display: grid;
    max-height: 50vh;
    overflow-y: auto;
  }

  h3 {
    padding: 8px 10px 4px;
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
  }

  .program {
    justify-content: flex-start;
    gap: 12px;
    min-width: 0;
    padding: 8px 10px;
  }

  .program[aria-pressed="true"] {
    background: var(--raised);
  }

  .program img,
  .program :global(svg) {
    flex: none;
    width: 24px;
    height: 24px;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 9px;
  }

  .rejected {
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--danger);
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 6px;
  }

  .actions:not(.armed) {
    pointer-events: none;
  }
</style>
