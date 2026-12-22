import type { AppError } from "./api";
import { hasMessage, t } from "./i18n.svelte";

/** Explains an error in the language of the user. */
export function describe(error: AppError): string {
  const key = `error.${error.code}`;
  // Core messages read "kind: detail". Only the detail is worth repeating.
  const detail = error.message.replace(/^[^:]+: /, "");
  return hasMessage(key) ? t(key, { message: detail }) : t("error.unexpected", { message: detail });
}
