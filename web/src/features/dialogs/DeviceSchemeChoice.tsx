import { useDescribe } from "../../api/session";
import { useDeviceScheme, type DeviceScheme } from "../../app/deviceScheme";
import { useI18n } from "../../i18n/i18n";
import { Segmented } from "../../ui/Segmented";

/** Light or dark for this device only, beside the account's mode. It takes effect at once. */
export function DeviceSchemeChoice() {
  const { t } = useI18n();
  const subject = useDescribe().who?.subject ?? "";
  const [device, setDevice] = useDeviceScheme(subject);
  if (!subject) return null;
  return (
    <div className="grid gap-1 py-1.5">
      <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1.5"><span>{t("onDevice")}</span>
        <Segmented label={t("onDevice")} value={device} onChange={(x) => setDevice(x as DeviceScheme)} options={[{ value: "account", label: t("onDeviceAccount") }, { value: "light", label: t("modeLight") }, { value: "dark", label: t("modeDark") }]} />
      </div>
      <p className="m-0 text-[13px] text-muted-foreground">{t("onDeviceHint")}</p>
      {/* stays in place, so the words that come into it are announced */}
      <p role="status" className="m-0 text-[13px] text-muted-foreground">{device !== "account" ? t("onDeviceOver") : ""}</p>
    </div>
  );
}
