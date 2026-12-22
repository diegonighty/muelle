import { type AgentQuestion, type AppError, type HostKey, type Program, asError } from "./api";
import { describe } from "./errors";
import { t } from "./i18n.svelte";

export type Dialog =
  | {
      kind: "confirm";
      title: string;
      body: string;
      confirm: string;
      danger?: boolean;
      alternative?: string;
    }
  | { kind: "prompt"; title: string; label: string; value: string; confirm: string }
  /** Answers with the path of a program, empty for the one of the system. */
  | { kind: "program"; title: string; programs: Program[]; selected: string }
  | { kind: "secret"; title: string; rejected: boolean }
  | { kind: "hostKey"; hostKey: HostKey }
  | { kind: "agent"; question: AgentQuestion }
  | { kind: "message"; title: string; body: string; hostKey?: HostKey; help?: string };

export type Answer = { action: "confirm" | "alternative"; text: string; remember: boolean };

interface Pending {
  id: number;
  dialog: Dialog;
  resolve: (answer: Answer | null) => void;
}

let nextId = 0;
const queue = $state<Pending[]>([]);

export const dialogs = {
  get current() {
    return queue[0];
  },
  /** Shows a dialog after the ones already waiting. `null` means dismissed. */
  ask(dialog: Dialog): Promise<Answer | null> {
    return new Promise((resolve) => queue.push({ id: nextId++, dialog, resolve }));
  },
  /** Removes the question of an agent that no longer needs an answer. */
  withdraw(id: string) {
    const index = queue.findIndex(
      ({ dialog }) => dialog.kind === "agent" && dialog.question.id === id,
    );
    if (index >= 0) queue.splice(index, 1)[0]?.resolve(null);
  },
  answer(answer: Answer | null) {
    queue.shift()?.resolve(answer);
  },
};

export function reportError(value: unknown) {
  const error: AppError = asError(value);
  void dialogs.ask({ kind: "message", title: t("error.title"), body: describe(error) });
}
