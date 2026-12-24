import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Suspense } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { link } from "../../api/link";
import { I18nProvider } from "../../i18n/i18n";

vi.mock("../../api/session", () => ({ usePrefs: () => ({}) }));
const { Activity } = await import("./Activity");
const { AddBox } = await import("./AddBox");
afterEach(() => vi.restoreAllMocks());

it("shows what was said on a task, written plainly or with formatting, and by whom", async () => {
  vi.spyOn(link, "call").mockImplementation((async () => ({ items: [
    { id: "c1", kind: "comment", at: 2000, actor: "u1", actor_display: "Ada", body: "Plain words" },
    { id: "c2", kind: "comment", at: 1000, actor: "u2", actor_display: "Ben", body: { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "Rich words" }] }] } },
  ] })) as never);
  render(<QueryClientProvider client={new QueryClient()}><I18nProvider lang="en"><Suspense><Activity project="p" target={{ type: "tasks.task", id: "t" }} writer={false} /></Suspense></I18nProvider></QueryClientProvider>);
  for (const words of ["Plain words", "Rich words", "Ada", "Ben"]) expect(await screen.findByText(words)).toBeTruthy();
});

it("tells what happened to it in words, with the name of whoever did it", async () => {
  vi.spyOn(link, "call").mockImplementation((async (op: string) => op === "projects.members" ? { members: [{ subject: "u1", display: "Ada", level: "owner" }] } : { items: [
    { id: "h1", source: "audit", kind: "tasks.updated", at: 2000, actor: "u1", data: { task: { id: "t", title: "Bed" }, changes: { due: [null, "x"] } } },
  ] }) as never);
  render(<QueryClientProvider client={new QueryClient()}><I18nProvider lang="en"><Suspense><Activity project="p" target={{ type: "tasks.task", id: "t" }} writer={false} /></Suspense></I18nProvider></QueryClientProvider>);
  expect(await screen.findByText("Ada changed Bed (Due)")).toBeTruthy();
  expect(screen.queryByText(/u1|tasks\.updated/)).toBeNull();
});

/** The task panel is a form. A form inside a form never hears its own submit in a browser: the page reloads and the words are lost. */
it("adds a comment from inside the task's form, without touching that form", async () => {
  const sent: [string, unknown][] = [];
  vi.spyOn(link, "call").mockImplementation((async (op: string, input: unknown) => { sent.push([op, input]); return { items: [] }; }) as never);
  const touched = vi.fn();
  const { container } = render(<QueryClientProvider client={new QueryClient()}><I18nProvider lang="en"><Suspense><form onSubmit={(e) => { e.preventDefault(); touched(); }} onInput={touched} onChange={touched}>
    <Activity project="p" target={{ type: "tasks.task", id: "t" }} writer />
  </form></Suspense></I18nProvider></QueryClientProvider>);
  const box = await screen.findByRole("textbox", { name: "Comments" });
  expect(container.querySelector("form form")).toBeNull();
  await userEvent.type(box, "Water them");
  await userEvent.click(screen.getByRole("button", { name: "Post" }));
  await waitFor(() => expect(sent.filter(([op]) => op === "discussion.add")).toHaveLength(1));
  expect(JSON.stringify(sent.find(([op]) => op === "discussion.add"))).toContain("Water them");
  expect((box as HTMLTextAreaElement).value).toBe("");
  expect(touched).not.toHaveBeenCalled();
});

it("adds a line with Enter, but not an empty one, nor while a word is still being composed", async () => {
  const added: string[] = [], submitted = vi.fn();
  render(<I18nProvider lang="en"><form onSubmit={(e) => { e.preventDefault(); submitted(); }}><AddBox label="Subtasks" onAdd={(v) => added.push(v)} /></form></I18nProvider>);
  const box = screen.getByRole("textbox", { name: "Subtasks" });
  await userEvent.type(box, "{Enter}  dig {Enter}");
  fireEvent.change(box, { target: { value: "half" } });
  fireEvent.keyDown(box, { key: "Enter", isComposing: true });
  expect(added).toEqual(["dig"]);
  expect(submitted).not.toHaveBeenCalled();
});
