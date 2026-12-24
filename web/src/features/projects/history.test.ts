import { expect, it } from "vitest";
import { historyLine, type HistoryEntry } from "./history";

const people = [{ subject: "u1", display: "Ada" }, { subject: "u2", display: "Ben" }];
const columns = [{ id: "s1", name: "Doing" }];
const say = (kind: string, data: Record<string, unknown>, lang: "en" | "ar" = "en") => historyLine(lang, { kind, actor: "u1", data } as HistoryEntry, people, columns);

it("says what happened in words, with everything filled in", () => {
  expect(say("tasks.updated", { task: { id: "t", title: "Bed" }, changes: { title: ["a", "b"], due: [null, "x"] } })).toBe("Ada changed Bed (Title, Due)");
  expect(say("tasks.updated", { task: { id: "t", title: "Bed" }, changes: { archived: [false, true] } })).toBe("Ada archived Bed");
  expect(say("tasks.updated", { task: { id: "t", title: "Bed" }, changes: { archived: [true, false] } })).toBe("Ada restored Bed");
  expect(say("tasks.moved", { task: "t", status: "s1", entity: { title: "Bed" } })).toBe("Ada moved Bed to Doing");
  expect(say("tasks.assigned", { task: "t", title: "Bed", assignee: "u2" })).toBe("Ada assigned Bed to Ben");
  expect(say("tasks.assigned", { task: "t", title: "Bed", assignee: null })).toBe("Ada assigned Bed to Nobody");
  expect(say("projects.shared", { project: "p", subject: "u2", level: "editor" })).toBe("Ada shared the project with Ben as Editor");
  expect(say("projects.updated", { project: "p", changes: { name: ["a", "b"], attributes: [[], []] } })).toBe("Ada changed the project (Name, Custom fields)");
});

it("knows comments of now and of older versions, on a task and on a page", () => {
  expect(say("comments.added", { on: { type: "tasks.task", id: "t" }, comment: {} })).toBe("Ada commented on a task");
  expect(say("comments.removed", { on: { type: "pages.page", id: "g" }, comment: "c" })).toBe("Ada removed a comment on a page");
  expect(say("discussion.added", { page: "g", comment: {} })).toBe("Ada commented on a page");
});

it("leaves no gap showing, whatever an entry lacks, and names what it has no words for", () => {
  for (const lang of ["en", "ar"] as const) for (const kind of ["projects.created", "projects.updated", "projects.shared", "projects.unshared", "tasks.created", "tasks.recurred", "tasks.updated", "tasks.moved", "tasks.removed", "tasks.assigned", "tasks.completed", "tasks.label_created", "tasks.label_removed", "pages.created", "pages.updated", "pages.moved", "pages.removed", "pages.style.saved", "pages.style.removed", "comments.added", "comments.removed", "discussion.added", "discussion.removed"]) {
    const line = say(kind, {}, lang);
    expect(line, kind).not.toMatch(/[{}]|undefined|null|\(\)/);
    if (!kind.startsWith("pages.style")) expect(line, `${lang} ${kind}`).not.toContain(kind);
  }
  expect(historyLine("en", { kind: "acme.done", actor: "u9" } as HistoryEntry, people, columns)).toBe("u9 · acme.done");
});
