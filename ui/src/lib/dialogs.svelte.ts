import { type AgentQuestion, type AppError, type HostKey, type Program, asError } from "./api";
import { describe } from "./errors";
import { t } from "./i18n.svelte";
import { type View, views } from "./views.svelte";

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
  /** Window that was in use, where it is shown. */
  view: View;
  resolve: (answer: Answer | null) => void;
}

let nextId = 0;
let queue = $state.raw<Pending[]>([]);

export const dialogs = {
  /** The question to show in a window, if it is the turn of one there. */
  currentIn(view: View): Pending | undefined {
    const [first] = queue;
    const place = first && views.all.includes(first.view) ? first.view : views.main;
    return place === view ? first : undefined;
  },
  /** Shows a dialog after the ones already waiting. `null` means dismissed. */
  ask(dialog: Dialog): Promise<Answer | null> {
    return new Promise((resolve) => 
      (queue = [...queue, { id: nextId++, dialog, view: views.current, resolve }]),
    );
  },
  /** Removes the question of an agent that no longer needs an answer. */
  withdraw(id: string) {
    const index = queue.findIndex(
      ({ dialog }) => dialog.kind === "agent" && dialog.question.id === id,
    );
    if (index < 0) return;
    const pending = queue[index];
    queue = queue.toSpliced(index, 1);
    pending?.resolve(null);
  },
  answer(answer: Answer | null) {
    const [first, ...rest] = queue;
    queue = rest;
    first?.resolve(answer);
  },
};

export function reportError(value: unknown) {
  const error: AppError = asError(value);
  void dialogs.ask({ kind: "message", title: t("error.title"), body: describe(error) });
}
