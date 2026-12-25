import { useState } from "react";
import { link } from "../../api/link";
import { useI18n } from "../../i18n/i18n";
import { Button } from "../../ui/Button";

/** The PINs set while this window is open, by link. The server keeps only a hash, so the answer that sets one is the only place to read it. */
export function useMadePins() {
  const [pins, setPins] = useState<Record<string, string>>({});
  const note = (answer: unknown) => {
    const a = answer as { id?: string; pin?: string | null } | null;
    if (a?.id && a.pin) setPins((all) => ({ ...all, [a.id!]: a.pin! }));
  };
  return { pins, note };
}

const fresh = () => Array.from(crypto.getRandomValues(new Uint8Array(5)), (b) => b.toString(16).padStart(2, "0")).join("");

export function PinLine({ id, pin, canChange, run }: { id: string; pin?: string; canChange: boolean; run: (f: () => Promise<unknown>) => Promise<void> }) {
  const { t } = useI18n();
  return (
    <div className="flex flex-wrap items-center gap-2 text-[13px]">
      {pin ? <p className="m-0"><b>{t("sharePin")}:</b> <code>{pin}</code> <span className="text-muted-foreground">{t("sharePinOnce")}</span></p>
        : canChange && <><span className="text-muted-foreground">{t("sharePinKept")}</span>
          <Button size="sm" onPress={() => void run(() => link.call("shares.update", { id, audience: "pin", pin: fresh() }))}>{t("sharePinNew")}</Button></>}
    </div>
  );
}
