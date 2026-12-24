import { textOf } from "../pages/text";
import { useQueryClient } from "@tanstack/react-query";
import { startTransition } from "react";
import { link } from "../../api/link";
import { useRead } from "../../api/hooks";
import { useI18n } from "../../i18n/i18n";
import { useDateFormat } from "../../lib/format";
import { AddBox } from "./AddBox";
import { historyLine } from "./history";

interface Item { id: string; source?: string; kind: string; at: number; actor?: string; data?: Record<string, unknown>; actor_display?: string; body?: unknown; text?: string }

/** The timeline of a task or page: what happened to it and the comments on it, newest first, with a box to add a comment. */
export function Activity({ project, target, writer, columns }: { project: string; columns?: { id: string; name: string }[]; target: { type: "tasks.task" | "pages.page"; id: string }; writer: boolean }) {
  const { t, lang } = useI18n();
  const f = useDateFormat();
  const qc = useQueryClient();
  const feed = useRead("timeline.feed", { project, target, limit: 30 }).data as { items: Item[] };
  const members = useRead("projects.members", { project }).data.members ?? [];
  const add = (text: string) => startTransition(async () => {
    const body = { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text }] }] };
    await link.call("discussion.add", { project, [target.type === "tasks.task" ? "task" : "page"]: target.id, body } as never);
    await qc.invalidateQueries({ predicate: (q) => /^(timeline|discussion)\./.test(String(q.queryKey[0])) });
  });
  return (
    <div>
      <h3 className="mb-2 text-[13px] font-semibold text-muted-foreground">{t("timeline")}</h3>
      {writer && (
        <AddBox className="mb-3" label={t("comments")} placeholder={t("write")} button={t("post")} onAdd={add} />
      )}
      <ul className="m-0 grid list-none gap-2 p-0">
        {feed.items.map((it) => it.source === "audit" ? (
          <li key={it.id} className="flex gap-3 px-2.5 text-[13px] text-muted-foreground"><span className="min-w-0 grow" dir="auto">{historyLine(lang, it, members, columns)}</span><span className="shrink-0 text-xs">{f.time(it.at)}</span></li>
        ) : (
          <li key={it.id} className="rounded-md border border-line p-2.5 text-[13px]">
            <div className="mb-0.5 flex items-center gap-2 text-muted-foreground"><b className="text-text">{it.actor_display ?? it.actor ?? ""}</b><span>{f.time(it.at)}</span></div>
            <div dir="auto">{typeof it.body === "string" ? it.body : it.body ? textOf(it.body) : it.text ?? it.kind}</div>
          </li>
        ))}
        {feed.items.length === 0 && <li className="text-muted-foreground">{t("none")}</li>}
      </ul>
    </div>
  );
}
