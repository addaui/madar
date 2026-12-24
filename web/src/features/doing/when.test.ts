import { describe, expect, it } from "vitest";
import { nextHere, say, type When } from "./when";
import { en } from "../../i18n/en";

const t = ((k: keyof typeof en, v: Record<string, string | number> = {}) => en[k].replace(/\{(\w+)\}/g, (_, n: string) => String(v[n]))) as never;
const local = (d: Date | null) => d && [d.getFullYear(), d.getMonth() + 1, d.getDate(), d.getHours(), d.getMinutes()].join(" ");

describe("when a schedule is due", () => {
  it("is said in words", () => {
    expect(say({ kind: "week", at: "09:00", days: [5, 1] }, t, "en-GB")).toBe("Every Monday and Friday at 09:00");
    expect(say({ kind: "week", at: "09:00", days: [1, 2, 3, 4, 5, 6, 7] }, t, "en-GB")).toBe("Every day at 09:00");
    expect(say({ kind: "month", at: "18:30", day: 31 }, t, "en-GB")).toBe("Every month on day 31 at 18:30");
    expect(say({ kind: "minutes", minutes: 30 }, t, "en")).toBe("Every 30 minutes");
  });
  it("comes next on the right day, and a month too short on its last", () => {
    const thursday = new Date(2026, 11, 24, 12, 0);
    const at = (w: When, now = thursday) => local(nextHere(w, now));
    expect(at({ kind: "week", at: "09:00", days: [1] })).toBe("2026 12 28 9 0");
    expect(at({ kind: "day", at: "09:00" })).toBe("2026 12 25 9 0");
    expect(at({ kind: "day", at: "13:00" })).toBe("2026 12 24 13 0");
    expect(at({ kind: "month", at: "08:00", day: 31 }, new Date(2027, 1, 1))).toBe("2027 2 28 8 0");
    expect(at({ kind: "day", at: "" })).toBeNull();
    expect(at({ kind: "week", at: "09:00", days: [] })).toBeNull();
  });
});
