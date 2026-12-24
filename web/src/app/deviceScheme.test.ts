import { QueryClient } from "@tanstack/react-query";
import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const calls: string[] = [];
vi.mock("../api/link", () => ({ link: { call: async (op: string) => { calls.push(op); return {}; } } }));

const { effectiveScheme, useDeviceScheme } = await import("./deviceScheme");
const { endSession, startSession } = await import("./session-change");
const { forgetThisDevice } = await import("./offline");

const of = (subject: string) => renderHook(() => useDeviceScheme(subject));
beforeEach(() => { calls.length = 0; localStorage.clear(); vi.restoreAllMocks(); });

describe("light or dark on this device", () => {
  it("follows the account until something else is chosen", () => {
    expect(of("ann").result.current[0]).toBe("account");
    expect(effectiveScheme("account", "dark")).toBe("dark");
    expect(effectiveScheme("account")).toBe("auto");
  });

  it("wins over the account, is kept in this browser, and calls nothing", () => {
    const view = of("bea");
    act(() => view.result.current[1]("light"));
    expect(view.result.current[0]).toBe("light");
    expect(localStorage.getItem("madar.scheme.bea")).toBe("light");
    expect(effectiveScheme("light", "dark")).toBe("light");
    expect(effectiveScheme("dark", "auto")).toBe("dark");
    expect(calls).toEqual([]);
  });

  it("is not shared between two people in one browser", () => {
    const ann = of("cyd"), bob = of("dee");
    act(() => ann.result.current[1]("dark"));
    expect(bob.result.current[0]).toBe("account");
    expect(of("dee").result.current[0]).toBe("account");
  });

  it("counts a stored value it does not know as following the account", () => {
    localStorage.setItem("madar.scheme.eve", "sepia");
    expect(of("eve").result.current[0]).toBe("account");
  });

  it("works until reload where the browser gives no storage", () => {
    const no = () => { throw new Error("no storage"); };
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(no);
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(no);
    const view = of("fay");
    expect(view.result.current[0]).toBe("account");
    act(() => view.result.current[1]("dark"));
    expect(view.result.current[0]).toBe("dark");
    expect(of("fay").result.current[0]).toBe("dark");
  });

  it("follows a choice made in another tab", () => {
    const view = of("gil");
    act(() => { localStorage.setItem("madar.scheme.gil", "dark"); dispatchEvent(new StorageEvent("storage", { key: "madar.scheme.gil" })); });
    expect(view.result.current[0]).toBe("dark");
  });

  it("offers no choice while nobody is signed in", () => {
    const view = of("");
    act(() => view.result.current[1]("dark"));
    expect(view.result.current[0]).toBe("account");
    expect(localStorage.length).toBe(0);
  });

  it("stays on the device through every clean-up of a session", async () => {
    localStorage.setItem("madar.scheme.hal", "light");
    const qc = new QueryClient();
    qc.setQueryDefaults(["describe"], { queryFn: async () => ({ who: null }) });
    await startSession(qc);
    await endSession(qc);
    await forgetThisDevice(qc);
    expect(localStorage.getItem("madar.scheme.hal")).toBe("light");
  });
});
