import { translate, type Lang } from "../../i18n/i18n";

export interface HistoryEntry { kind: string; actor?: string; data?: Record<string, unknown> }
interface Person { subject: string; display?: string | null }
interface Column { id: string; name: string }

/** What a change calls a field, where people know it by another word. */
const FIELD: Record<string, string> = { attributes: "custom", statuses: "status" };
const word = (v: unknown) => (typeof v === "string" && v ? v : undefined);

/** One entry of the history as a sentence. What an entry does not say is left out or said in general, never shown as a gap. */
export function historyLine(lang: Lang, e: HistoryEntry, people: Person[], columns: Column[] = []): string {
  const d = e.data ?? {}, say = (key: string) => translate(lang, key);
  const inside = (k: string) => (d[k] ?? {}) as Record<string, unknown>;
  const who = (s: unknown) => people.find((p) => p.subject === s)?.display ?? word(s) ?? say("nobody");
  const changes = inside("changes"), changed = Object.keys(changes);
  let kind = e.kind.replace(/^discussion\./, "comments.");
  if (kind === "tasks.updated" && changed.length === 1 && changed[0] === "archived") kind = (changes.archived as unknown[])[1] ? "tasks.archived" : "tasks.restored";
  const onPage = kind.startsWith("pages.") || inside("on").type === "pages.page" || word(d.page) !== undefined;
  const params = {
    actor: who(e.actor),
    task: word(inside("task").title) ?? word(d.title) ?? word(inside("entity").title) ?? say(onPage ? "aPage" : "aTask"),
    name: word(d.name) ?? "",
    who: who(d.subject ?? d.assignee),
    level: word(d.level) ? say(String(d.level)) : "",
    status: columns.find((c) => c.id === d.status)?.name ?? say("status"),
    fields: changed.map((f) => say(FIELD[f] ?? f)).join(lang === "ar" ? "، " : ", "),
  };
  const key = "h" + kind.charAt(0).toUpperCase() + kind.slice(1).replace(/\./g, "_");
  const line = translate(lang, key, params);
  return line === key ? `${params.actor} · ${e.kind}` : line.replace(/\s*\(\)/, "").trim();
}
