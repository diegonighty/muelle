<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { app } from "../lib/state.svelte";
</script>

<section class="enter">
  <h1>{t("welcome.title")}</h1>
  <p class="muted">{t("welcome.body")}</p>
  <button class="button primary" onclick={() => app.openForm(null)}>{t("tabs.new")}</button>
</section>

<style>
  section {
    display: grid;
    flex: 1;
    place-content: center;
    justify-items: center;
    gap: 6px;
  }

  h1 {
    font-size: 20px;
    font-weight: 600;
  }

  button {
    margin-top: 14px;
  }
</style>
