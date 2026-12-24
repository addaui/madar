import { useEffect, useRef, useState } from "react";
import { FACE } from "../../api/face";
import { link } from "../../api/link";
import { useI18n } from "../../i18n/i18n";
import { Button } from "../../ui/Button";
import { TextArea } from "../../ui/Field";
import type { Preview } from "./look";

/** What a pasted look would change and what of it is left out, in words. */
export interface Comparison { changes: { key: string; label: string; from: string; to: string }[]; leftOut: { key: string; label: string; why: string }[] }

/** A pasted text may name very many keys: this many of each list are shown, the rest counted. */
const ROWS = 50;

/** A box for a copied look. The server reads the text; what it would change is shown before anything is used. */
export function PasteLook({ onUse, onCancel, compare }: { onUse: (look: Preview) => void; onCancel: () => void; compare: (look: Preview) => Comparison }) {
  const { t, lang } = useI18n();
  const [text, setText] = useState("");
  const [checking, setChecking] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [answer, setAnswer] = useState<Preview | null>(null);
  /** Counts the texts: an answer for an earlier one is ignored. */
  const asked = useRef(0);
  const region = useRef<HTMLElement>(null);
  useEffect(() => { region.current?.focus(); }, [answer]);

  const type = (next: string) => { asked.current++; setText(next); setChecking(false); setProblem(null); setAnswer(null); };
  const check = async () => {
    const mine = ++asked.current;
    setChecking(true); setProblem(null); setAnswer(null);
    try {
      const out = (await link.call("appearance.preview", { look: text, face: FACE })) as Preview;
      if (mine === asked.current) setAnswer(out);
    } catch (e) {
      const { reason, message } = e as { reason?: string; message: string };
      if (mine === asked.current) setProblem(reason === "appearance.not_a_look" ? t("lookBad") : t("lookCheckFailed") + ": " + message);
    }
    if (mine === asked.current) setChecking(false);
  };

  const found = answer && compare(answer);
  const more = (count: number) => count > ROWS && <p className="m-0 text-muted-foreground">{t("andMore", { count: count - ROWS })}</p>;
  return (
    <div role="group" aria-label={t("importLook")} className="mt-3 grid gap-2">
      <TextArea rows={6} dir="ltr" autoFocus value={text} onChange={type} placeholder={t("importPh")} label={t("importLook")} />
      <p role="status" className="m-0 text-[13px] text-muted-foreground">
        {checking ? t("checking") : found ? t("lookSummary", { changes: found.changes.length, left: found.leftOut.length }) : ""}
      </p>
      {problem && <p role="alert" className="m-0 text-[13px] text-danger">{problem}</p>}
      {/* the focus moves here when the answer is in */}
      {found && (
        <section ref={region} tabIndex={-1} aria-label={t("lookChanges")} className="grid gap-2 rounded-md border border-line p-2.5 text-[13px] outline-none focus-visible:outline-2 focus-visible:outline-brand">
          <div className="max-h-[32vh] overflow-auto">
            <h3 className="m-0 mb-1 text-[13px] font-semibold">{t("lookChanges")}</h3>
            {found.changes.length ? (
              <ul className="m-0 list-none p-0">
                {found.changes.slice(0, ROWS).map((c) => (
                  <li key={c.key} className="py-0.5"><span className="font-medium">{c.label}</span>: <bdi>{c.from}</bdi> <span aria-hidden="true">{lang === "ar" ? "←" : "→"}</span> <span className="sr-only">{t("changesTo")}</span> <bdi>{c.to}</bdi></li>
                ))}
              </ul>
            ) : <p className="m-0">{t("lookNoChanges")}</p>}
            {more(found.changes.length)}
            {found.leftOut.length > 0 && (
              <>
                <h3 className="m-0 mb-1 mt-2 text-[13px] font-semibold">{t("lookLeftOut")}</h3>
                <ul className="m-0 list-none p-0 text-muted-foreground">
                  {found.leftOut.slice(0, ROWS).map((o) => <li key={o.key} className="py-0.5"><bdi className="font-medium">{o.label}</bdi>: {o.why}</li>)}
                </ul>
                {more(found.leftOut.length)}
              </>
            )}
          </div>
          <div><Button size="sm" kind="primary" onPress={() => onUse(answer!)}>{t("useLook")}</Button></div>
        </section>
      )}
      {/* stays when the answer comes: the window takes the focus back when the button that had it is removed */}
      <div className="flex flex-wrap gap-2"><Button size="sm" isPending={checking} isDisabled={!text.trim()} onPress={() => void check()}>{t("showChanges")}</Button><Button size="sm" onPress={onCancel}>{t("cancel")}</Button></div>
    </div>
  );
}
