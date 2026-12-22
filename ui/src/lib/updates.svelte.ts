import { api } from "./api";
import { dialogs, reportError } from "./dialogs.svelte";
import { t } from "./i18n.svelte";

/** New versions of Muelle. */
class Updates {
  /** The newer version, if one was found. */
  version = $state<string | null>(null);
  status = $state<"idle" | "checking" | "current" | "installing">("idle");
  /** Part that has been downloaded, from 0 to 1. */
  progress = $state(0);

  /** Looks for a new version. Failing only matters to whoever asked for it. */
  async check({ quiet }: { quiet: boolean }) {
    if (this.status === "checking" || this.status === "installing") return;
    this.status = "checking";
    try {
      this.version = await api.checkUpdate();
      this.status = this.version ? "idle" : "current";
    } catch (error) {
      this.status = "idle";
      if (quiet) console.warn("could not look for updates", error);
      else reportError(error);
    }
  }

  async install() {
    const { version } = this;
    if (!version || this.status === "installing") return;
    const answer = await dialogs.ask({
      kind: "confirm",
      title: t("update.title", { version }),
      body: t("update.body"),
      confirm: t("update.install"),
    });
    if (!answer) return;
    this.status = "installing";
    this.progress = 0;
    try {
      await api.installUpdate(({ downloaded, total }) => {
        this.progress = total ? Math.min(downloaded / total, 1) : 0;
      });
    } catch (error) {
      reportError(error);
    } finally {
      this.status = "idle";
    }
  }
}

export const updates = new Updates();
