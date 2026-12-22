import { EditorView } from "@codemirror/view";
import { undo } from "@codemirror/commands";
import { beforeEach, expect, it, vi } from "vitest";
import { connectFake, FakeVault } from "../src/api/fake";
import { Documents } from "../src/documents";
import { markdown } from "../src/viewers/markdown";
import { findText } from "../src/viewers/markdown/find";
import { Workbench } from "../src/workbench";

let vault: FakeVault;
let documents: Documents;
let workbench: Workbench;

beforeEach(async () => {
  // happy-dom reports selection changes immediately, which no real browser does.
  vi.spyOn(EditorView.prototype, "focus").mockImplementation(() => {});
  document.body.innerHTML = '<div id="app"></div>';
  vault = new FakeVault({ "a.md": "one\r\ntwo\nthree", "b.md": "b" });
  documents = new Documents(vault);
  workbench = new Workbench(document.getElementById("app")!, connectFake(vault), vault, documents, {
    md: async () => markdown,
  });
  await workbench.start({ api: vault, documents, workbench }, []);
  await workbench.openFile({ path: "a.md" });
});

const button = () => document.querySelector<HTMLElement>(".edit")!;
const showing = () => document.querySelector<HTMLElement>(".viewer")!.dataset.show;
const view = () => EditorView.findFromDOM(document.querySelector<HTMLElement>(".cm-editor")!)!;
const type = (text: string, at = 0) => view().dispatch({ changes: { from: at, insert: text }, userEvent: "input" });

it("shows the formatted note until Edit is clicked, and again after Done", async () => {
  expect(showing()).toBe("formatted");
  expect(document.querySelector(".cm-editor")).toBeNull();
  expect(button().textContent).toBe("Edit");
  button().click();
  expect(showing()).toBe("source");
  expect(button().textContent).toBe("Done");
  type("New ");
  button().click();
  expect(showing()).toBe("formatted");
  await vi.waitFor(() => expect(document.querySelector("article")!.textContent).toContain("New one"));
});

it("opens other notes formatted, but keeps a tab that is being edited", async () => {
  await workbench.run("toggle-edit");
  await workbench.openFile({ path: "b.md", newTab: true });
  expect(showing()).toBe("formatted");
  await workbench.openFile({ path: "a.md" });
  expect(showing()).toBe("source");
});

it("opens an empty note ready for typing", async () => {
  await vault.createNote("new.md", "");
  await workbench.openFile({ path: "new.md" });
  expect(showing()).toBe("source");
});

it("finds text in the formatted note without showing the source", async () => {
  vault.render = async () => "<p>A <b>big</b> cat.</p><p>Big\ncat</p><p>big</p><p>cat</p>";
  await workbench.openFile({ path: "b.md" });
  await vi.waitFor(() => expect(document.querySelector("article b")).not.toBeNull());
  await workbench.run("find");
  const field = document.querySelector<HTMLInputElement>(".find input")!;
  field.value = "big cat";
  field.dispatchEvent(new Event("input"));
  expect(document.querySelector(".find .hint")!.textContent).toBe("1 of 2");
  expect(findText(document.querySelector("article")!, "big cat").map(String)).toEqual(["big cat", "Big\ncat"]);
  expect(showing()).toBe("formatted");
});

it("saves edits and leaves mixed line endings alone", async () => {
  button().click();
  type("X");
  await documents.flush();
  expect(vault.files.get("a.md")).toBe("Xone\r\ntwo\nthree");
});

it("still saves after leaving a tab and coming back", async () => {
  button().click();
  type("1");
  await workbench.openFile({ path: "b.md", newTab: true });
  await vi.waitFor(() => expect(documents.find("a.md")).toBeUndefined());
  // Changed elsewhere in the meantime: the restored editor must show it.
  vault.writeOutside("a.md", "1one\r\ntwo\nthree four");
  await workbench.openFile({ path: "a.md" });
  expect(view().state.doc.toString()).toBe("1one\r\ntwo\nthree four");
  type("2");
  expect(documents.find("a.md")!.unsaved).toBe(true);
  await documents.flush();
  expect(vault.files.get("a.md")).toBe("21one\r\ntwo\nthree four");
  // Undo reaches back to before the switch, without undoing the outside change.
  undo(view());
  undo(view());
  expect(view().state.doc.toString()).toBe("one\r\ntwo\nthree four");
});

it("takes over outside changes without marking them as edits, and keeps the cursor", async () => {
  button().click();
  view().dispatch({ selection: { anchor: 6 } });
  vault.writeOutside("a.md", "zero\none\r\ntwo\nthree");
  await vi.waitFor(() => expect(view().state.doc.toString()).toBe("zero\none\r\ntwo\nthree"));
  expect(view().state.selection.main.anchor).toBe(11);
  expect(documents.find("a.md")!.unsaved).toBe(false);
});

it("creates the note behind an unresolved link", async () => {
  vault.render = async () => '<a class="unresolved" href="#" data-path="new idea" data-kind="wiki">x</a>';
  await workbench.openFile({ path: "b.md" });
  await vi.waitFor(() => expect(document.querySelector("a.unresolved")).not.toBeNull());
  document.querySelector<HTMLElement>("a.unresolved")!.click();
  await vi.waitFor(() => expect(workbench.active).toBe("new idea.md"));
  expect(vault.files.get("new idea.md")).toBe("");
});
