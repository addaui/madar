import { FACE } from "../../api/face";
import { useRead } from "../../api/hooks";
import { themesOf, useDescribe, useHasOp, usePrefs } from "../../api/session";
import { inLang, useI18n } from "../../i18n/i18n";
import { Button } from "../../ui/Button";
import { useUnavailableEmojiSets } from "../../ui/emoji";
import { About } from "./About";
import { ApiKeys } from "./ApiKeys";
import { Connections } from "./Connections";
import { DeviceSchemeChoice } from "./DeviceSchemeChoice";
import { Window } from "./Dialog";
import { usePrefsSaver } from "./prefsSaver";
import { SettingControl, type Setting } from "./SettingControl";

/** The groups this page has a heading for; a plugin's other groups are listed under Other. */
const GROUPS = ["appearance", "account", "behaviour", "other"];
const groupOf = (i: Setting) => (i.group && GROUPS.includes(i.group) ? i.group : "other");

/**
 * Not offered here though declared: no style or code of Madar acts on them (deleting always asks). A stored value stays, for another
 * app may act on it. Whoever makes one work takes it off this list.
 */
const NO_EFFECT = ["density", "confirm_before_delete", "tasks.due_soon_days", "projects.default_tab"];

/** Preferences, built from the schema the plugins declare. Each change is saved at once. */
export function Settings({ onClose, onAppearance, onFeatures }: { onClose: () => void; onAppearance: () => void; onFeatures: () => void }) {
  const { t, lang } = useI18n();
  const prefs = usePrefs() as Record<string, unknown>;
  const describe = useDescribe();
  // what this app would do nothing with is not shown; the Features page names it
  const items = (useRead("prefs.schema", { face: FACE }).data as { items: Setting[] }).items.filter((i) => i.used !== false && !NO_EFFECT.includes(i.key));
  const themes = themesOf(describe);
  const noFont = useUnavailableEmojiSets();
  const canManageFeatures = useHasOp("features.list");
  const { drafts, refused, save } = usePrefsSaver();
  const groups = [...new Set(items.map(groupOf))].sort((a, b) => Number(a === "other") - Number(b === "other"));
  const label = (it: Setting) => inLang(it.label, lang);
  // the theme is drawn as the choice of an installed one; an emoji set this device cannot show is named so and cannot be chosen
  const drawn = (it: Setting): Setting => {
    if (it.key === "theme") return { ...it, type: "choice", choices: themes.map((th) => { const value = th.id.replace(/^@nuah\/theme-/, ""); return { value, label: { en: th.name ?? value } }; }) };
    if (it.key === "emoji.set") return { ...it, choices: it.choices?.map((c) => (noFont.has(c.value) ? { ...c, label: { en: inLang(c.label, lang) + " · " + t("notOnDevice") }, disabled: true } : c)) };
    return it;
  };
  return (
    <Window title={t("settings")} onClose={onClose} wide>
      {canManageFeatures && <section className="mb-4 flex items-center justify-between gap-3 rounded-md border border-line p-3"><span>{t("featuresIntro").split(".")[0]}.</span><Button onPress={onFeatures}>{t("featuresBtn")}</Button></section>}
      {groups.map((g) => (
        <section key={g} className="mb-4 rounded-md border border-line p-3">
          <h2 className="m-0 mb-2 text-[13px] font-semibold uppercase tracking-wide text-muted-foreground">{t(("g_" + g) as "g_other")}</h2>
          {items.filter((i) => groupOf(i) === g).map((it) => (
            <div key={it.key}>
              <div className="flex items-center justify-between gap-3 py-1.5"><span>{label(it)}</span>
                {/* the last value chosen, answered for or not */}
                <SettingControl item={drawn(it)} value={drafts[it.key] ?? prefs[it.key] ?? it.default} onChange={(x) => save(it.key, x)} />
              </div>
              {refused[it.key] !== undefined && <p role="alert" className="m-0 text-end text-[13px] text-danger">{t("notSaved")}: <bdi>{refused[it.key]}</bdi></p>}
              {it.key === "scheme" && <DeviceSchemeChoice />}
            </div>
          ))}
          {g === "appearance" && describe.operations["appearance.schema"] && <div className="flex items-center justify-between gap-3 py-1.5"><label>{t("customize")}</label><Button onPress={onAppearance}>{t("customizeBtn")}</Button></div>}
        </section>
      ))}
      <Connections />
      <ApiKeys />
      <About />
    </Window>
  );
}
