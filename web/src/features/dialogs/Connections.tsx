import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { link } from "../../api/link";
import { useHasOp } from "../../api/session";
import { inLang, useI18n, type Label } from "../../i18n/i18n";
import { Button } from "../../ui/Button";
import { TextArea, TextField } from "../../ui/Field";
import { Icon } from "../../ui/Icon";
import { askConfirm } from "../../ui/overlays";

interface Kind { id: string; plugin?: string; title: Label; description?: Label | null; icon?: string | null; available: boolean; fields: { key: string; title: Label; kind: "secret" | "text"; required?: boolean; multiline?: boolean; hint?: Label }[] }
interface Connection { id: string; title: Label; label?: string | null; account?: string | null; status: string; message?: string | null }

const call = (op: string, input: object) => link.call(op as never, input as never) as Promise<unknown>;
const said = (e: unknown) => (e instanceof Error ? e.message : String(e));

/**
 * Settings, Connections: the services a person connected, drawn from what the plugins of `connections.kind` ask for. A key goes from its
 * field to the plugin that keeps it and never comes back.
 */
export function Connections() {
  const { t, lang } = useI18n();
  const qc = useQueryClient();
  const can = useHasOp("connections.connect");
  const kinds = useQuery({ queryKey: ["connections.kinds"], queryFn: () => call("connections.kinds", {}) as Promise<{ kinds: Kind[] }>, enabled: can }).data?.kinds ?? [];
  const list = useQuery({ queryKey: ["connections.list"], queryFn: () => call("connections.list", {}) as Promise<{ connections: Connection[] }>, enabled: can }).data?.connections ?? [];
  const [adding, setAdding] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [wrong, setWrong] = useState<string | null>(null);
  const offered = kinds.filter((k) => k.available);
  if (!can || (!offered.length && !list.length)) return null;

  const refresh = () => qc.invalidateQueries({ queryKey: ["connections.list"] });
  const act = async (id: string, what: () => Promise<unknown>) => {
    setBusy(id);
    setWrong(null);
    try { await what(); } catch (e) { setWrong(said(e)); }
    await refresh();
    setBusy(null);
  };
  const remove = async (c: Connection) => {
    if (await askConfirm(t("connRemoveAsk", { name: c.label ?? c.account ?? inLang(c.title, lang) }), { action: t("connRemove") })) await act(c.id, () => call("connections.disconnect", { id: c.id }));
  };
  return (
    <section className="mb-4 grid gap-3 rounded-md border border-line p-3" aria-labelledby="connections-title">
      <h2 id="connections-title" className="m-0 text-[13px] font-semibold uppercase tracking-wide text-muted-foreground">{t("connTitle")}</h2>
      <p className="m-0 text-sm text-muted-foreground">{t("connIntro")}</p>
      {list.length > 0 && (
        <ul className="m-0 grid list-none gap-2 p-0">
          {list.map((c) => (
            <li key={c.id} className="flex flex-wrap items-center justify-between gap-3 py-1">
              <span className="grid min-w-0">
                <span><span className="font-medium">{c.label ?? inLang(c.title, lang)}</span> <bdi className="text-sm text-muted-foreground">{c.account}</bdi></span>
                <span className={c.status === "active" ? "text-[13px] text-muted-foreground" : "text-[13px] text-danger"}>{c.status === "active" ? t("connActive") : c.message || (c.status === "connecting" ? t("connBusy") : t("connBroken"))}</span>
              </span>
              <span className="flex gap-2">
                <Button size="sm" isPending={busy === c.id} onPress={() => void act(c.id, () => call("connections.check", { id: c.id }))}>{t("connCheck")}</Button>
                <Button size="sm" isPending={busy === c.id} onPress={() => void remove(c)}>{t("connRemove")}</Button>
              </span>
            </li>
          ))}
        </ul>
      )}
      {wrong && <p role="alert" className="m-0 text-[13px] text-danger">{wrong}</p>}
      {offered.map((k) => adding === k.id
        ? <Connect key={k.id} kind={k} onEnd={() => { setAdding(null); void refresh(); }} />
        : (
          <div key={k.id} className="flex items-center justify-between gap-3">
            <span className="flex items-center gap-2"><Icon name={k.icon ?? "globe"} /><span className="grid"><span>{inLang(k.title, lang)}</span>{k.description && <span className="text-[13px] text-muted-foreground">{inLang(k.description, lang)}</span>}</span></span>
            <Button aria-label={`${t("connConnect")}: ${inLang(k.title, lang)}`} onPress={() => setAdding(k.id)}>{t("connConnect")}</Button>
          </div>
        ))}
    </section>
  );
}

/** The fields a kind asks for. They are kept when it refuses, and gone when it connected. */
function Connect({ kind, onEnd }: { kind: Kind; onEnd: () => void }) {
  const { t, lang } = useI18n();
  const [fields, setFields] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [wrong, setWrong] = useState<string | null>(null);
  const missing = kind.fields.some((f) => f.required && !fields[f.key]?.trim());
  const connect = async (e: FormEvent) => {
    e.preventDefault();
    if (missing || busy) return;
    setBusy(true);
    setWrong(null);
    try {
      await call("connections.connect", { kind: kind.id, fields });
      onEnd();
    } catch (x) {
      setWrong(said(x));
      setBusy(false);
    }
  };
  return (
    <form className="grid gap-3 rounded-md bg-soft p-3" aria-label={inLang(kind.title, lang)} onSubmit={(e) => void connect(e)}>
      <span className="font-medium">{inLang(kind.title, lang)}</span>
      {kind.fields.map((f, i) => {
        const same = { label: inLang(f.title, lang), showLabel: true, value: fields[f.key] ?? "", onChange: (v: string) => setFields((was) => ({ ...was, [f.key]: v })), description: f.hint && inLang(f.hint, lang), autoFocus: i === 0, spellCheck: false };
        return f.multiline ? <TextArea key={f.key} {...same} /> : <TextField key={f.key} {...same} dir="ltr" autoComplete={f.kind === "secret" ? "new-password" : "off"} type={f.kind === "secret" ? "password" : "text"} />;
      })}
      {wrong && <p role="alert" className="m-0 text-[13px] text-danger">{wrong}</p>}
      <span className="flex justify-end gap-2">
        <Button onPress={onEnd}>{t("connCancel")}</Button>
        <Button kind="primary" type="submit" isPending={busy} isDisabled={missing}>{t("connConnect")}</Button>
      </span>
    </form>
  );
}
