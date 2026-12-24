import { QueryClient } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

/** The saves not answered yet, in the order they were sent. */
let held: { input: object; answer: (out: object) => void; refuse: (why: string) => void }[] = [];
vi.mock("../../api/link", () => ({
  link: { call: (_: string, input: object) => new Promise((res, rej) => held.push({ input, answer: res, refuse: (why) => rej(new Error(why)) })) },
}));
vi.mock("../../app/offline", () => ({ forgetStored: vi.fn(async () => {}) }));
const { saverOf } = await import("./prefsSaver");
const { endSession, startSession } = await import("../../app/session-change");

const sent = () => held.map((h) => h.input);
const tick = () => new Promise((res) => setTimeout(res, 0));
let qc: QueryClient;
const prefs = () => qc.getQueryData(["prefs.get", {}]);

beforeEach(() => {
  held = [];
  qc = new QueryClient();
  qc.setQueryDefaults(["describe"], { queryFn: async () => ({ who: null }) });
});

describe("settings waiting to be saved", () => {
  it.each([["ends", endSession], ["starts anew", startSession]])("are dropped with their drafts when the session %s, and the old answer is not kept", async (_, change) => {
    const saver = saverOf(qc);
    saver.subscribe(() => undefined);
    saver.save("a.one", 1);
    saver.save("a.two", 2);
    await tick();
    expect(sent()).toEqual([{ "a.one": 1 }]);
    await change(qc);
    expect(saver.state()).toEqual({ drafts: {}, refused: {} });
    held[0]!.answer({ "a.one": 1 });
    await tick();
    expect(prefs()).toBeUndefined();
    expect(sent()).toEqual([{ "a.one": 1 }]);
  });

  it("of the next session do not wait for an answer of the old one, which changes nothing when it comes", async () => {
    const saver = saverOf(qc);
    saver.subscribe(() => undefined);
    saver.save("a.one", 1);
    await tick();
    await endSession(qc);
    saver.save("a.one", 5);
    await tick();
    expect(sent()).toEqual([{ "a.one": 1 }, { "a.one": 5 }]);
    held[0]!.refuse("sign in first");
    await tick();
    expect(saver.state()).toEqual({ drafts: { "a.one": 5 }, refused: {} });
  });

  it("forget a refusal that arrives when no window can show it", async () => {
    const saver = saverOf(qc);
    const close = saver.subscribe(() => undefined);
    saver.save("a.one", 1);
    await tick();
    close();
    held[0]!.refuse("busy");
    await tick();
    expect(saver.state()).toEqual({ drafts: {}, refused: {} });
  });

  it("make another job wait its turn, and a job of an ended session does not run", async () => {
    const saver = saverOf(qc);
    saver.save("a.one", 1);
    const job = vi.fn(async () => "done");
    const first = saver.after(job);
    await tick();
    expect(job).not.toHaveBeenCalled();
    held[0]!.answer({});
    expect(await first).toBe("done");
    saver.save("a.two", 2);
    const second = saver.after(job);
    await tick();
    await endSession(qc);
    held[1]!.answer({});
    expect(await second).toBeUndefined();
    expect(job).toHaveBeenCalledTimes(1);
  });
});
