import { beforeEach, expect, it, vi } from "vitest";
import { connectFake, FakeVault } from "../src/api/fake";
import { Documents } from "../src/documents";
import { conflicts } from "../src/features/conflicts";
import { rename } from "../src/features/rename";
import { search } from "../src/features/search";
import { tree } from "../src/features/tree";
import { type Viewer, Workbench } from "../src/workbench";

let vault: FakeVault;
let documents: Documents;
let workbench: Workbench;
const log: string[] = [];

/** Shows a note without a real editor. */
function plainViewer(): Viewer {
  let release = () => {};
  return {
    async mount(_el, path, at, state) {
      const doc = await documents.open(path);
      release = () => documents.release(doc);
      log.push(`show ${path} ${JSON.stringify(at ?? null)} ${JSON.stringify(state ?? null)}`);
    },
    goTo: (at) => void log.push(`go ${JSON.stringify(at)}`),
    destroy: () => (release(), "kept"),
  };
}

beforeEach(async () => {
  document.body.innerHTML = '<div id="app"></div>';
  log.length = 0;
  HTMLDialogElement.prototype.showModal ??= function () {};
  vault = new FakeVault({ "a.md": "to [b](x/plan.md)", "x/plan.md": "b", "y/plan.md": "", "r.zip": "" });
  documents = new Documents(vault);
  workbench = new Workbench(document.getElementById("app")!, connectFake(vault), vault, documents, {
    md: async () => plainViewer,
  });
  await workbench.start({ api: vault, documents, workbench }, [tree, search, rename, conflicts]);
});

const tabs = () => [...document.querySelectorAll(".tab")].map((t) => t.textContent!.replace("×", ""));
const click = (label: string) =>
  [...document.querySelectorAll<HTMLElement>("button")].findLast((b) => b.textContent === label)!.click();
const tick = () => new Promise((done) => setTimeout(done, 20));

it("opens files in tabs and tells equal names apart", async () => {
  await workbench.openFile({ path: "a.md" });
  await workbench.openFile({ path: "x/plan.md", newTab: true });
  await workbench.openFile({ path: "y/plan.md" });
  expect(tabs()).toEqual(["a", "plany"]);
  await workbench.openFile({ path: "a.md", at: { line: 3 } });
  await workbench.openFile({ path: "a.md", at: { line: 4 } });
  expect(log.slice(-2)).toEqual(['show a.md {"line":3} "kept"', 'go {"line":4}']);
  await workbench.run("back");
  await workbench.run("back");
  expect(workbench.active).toBe("y/plan.md");
});

it("hands other files to their own app and shows folders in the tree", async () => {
  await workbench.openFile({ path: "r.zip" });
  expect(vault.calls).toEqual(["open r.zip"]);
  await workbench.openFile({ path: "x" });
  expect(document.querySelector(".row.selected")!.textContent).toContain("x");
  expect(tabs()).toEqual([]);
});

it("renames with links after confirming, and tabs follow", async () => {
  await workbench.openFile({ path: "x/plan.md" });
  void workbench.run("rename");
  await tick();
  document.querySelector<HTMLInputElement>("dialog input")!.value = "z/new plan";
  click("Rename");
  await tick();
  expect(document.querySelector("dialog")!.textContent).toContain("1 link in 1 note will be updated: a.md");
  expect(vault.files.has("x/plan.md")).toBe(true);
  click("Rename");
  await tick();
  expect(vault.files.get("a.md")).toBe("to [b](z/new plan.md)");
  expect(workbench.active).toBe("z/new plan.md");
  click("Undo");
  await tick();
  expect(vault.files.get("a.md")).toBe("to [b](x/plan.md)");
  expect(tabs()).toEqual(["planx"]);
});

it("does not quit or close with unsaved edits unless told to", async () => {
  await workbench.openFile({ path: "a.md" });
  documents.find("a.md")!.edited(() => "mine");
  vault.writeOutside("a.md", "theirs");
  await tick();
  expect(document.querySelector<HTMLElement>(".conflict")!.hidden).toBe(false);
  void workbench.run("quit");
  await tick();
  click("Keep Open");
  await tick();
  expect(vault.calls).not.toContain("quit");
  void workbench.run("close-tab");
  await tick();
  click("Keep Open");
  await tick();
  expect(tabs()).toEqual(["a"]);
  click("Use Disk Version");
  await tick();
  await workbench.run("quit");
  expect(vault.calls).toContain("quit");
});

it("saves before quitting", async () => {
  await workbench.openFile({ path: "a.md" });
  documents.find("a.md")!.edited(() => "last words");
  await workbench.run("quit");
  expect(vault.files.get("a.md")).toBe("last words");
  expect(vault.calls).toEqual(["save a.md", "quit"]);
});

it("searches and opens at the line", async () => {
  const field = document.querySelector<HTMLInputElement>(".search input")!;
  field.value = "plan";
  field.dispatchEvent(new Event("input"));
  await vi.waitFor(() => expect(document.querySelector(".result mark")!.textContent).toBe("plan"));
  document.querySelector<HTMLElement>(".result")!.click();
  await tick();
  expect(log.at(-1)).toContain('show a.md {"line":1}');
});

it("looks for other files only in folders that are open", async () => {
  const names = () => [...document.querySelectorAll(".row .name")].map((el) => el.textContent);
  vault.files.set("x/b.docx", "");
  vault.files.set("x/z.docx", "");
  const asked = vi.spyOn(vault, "otherFiles");
  expect(names()).toEqual(["x", "y", "a", "r.zip"]);
  document.querySelector<HTMLElement>('.row[title="x"]')!.click();
  await tick();
  expect(names()).toEqual(["x", "b.docx", "plan", "z.docx", "y", "a", "r.zip"]);
  expect(asked.mock.calls).toEqual([["x"]]);

  // Another program changes files that the core doesn't keep track of.
  vault.files.delete("x/b.docx");
  vault.emit({ type: "fileChanged", path: "x/b.docx" });
  vault.emit({ type: "fileChanged", path: "y/other.docx" });
  await vi.waitFor(() => expect(names()).toEqual(["x", "plan", "z.docx", "y", "a", "r.zip"]));
  expect(asked.mock.calls).toEqual([["x"], ["x"]]);
});

it("copies the path of files and folders, but not of empty space", async () => {
  const menuOn = (el: Element) => {
    el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    const labels = [...document.querySelectorAll(".menu button")].map((b) => b.textContent);
    return labels.filter((label) => label!.startsWith("Copy"));
  };
  const copied = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  vault.writeOutside("여행 2025/my plan.md", "");
  await workbench.openFile({ path: "여행 2025/my plan.md" });
  for (const path of ["여행 2025", "여행 2025/my plan.md"]) {
    for (const [label, text] of [["Copy Path from Vault Root", path], ["Copy System Path", `/sample/${path}`]]) {
      expect(menuOn(document.querySelector(`.row[title="${path}"]`)!)).toHaveLength(2);
      click(label!);
      expect(copied).toHaveBeenLastCalledWith(text);
    }
  }
  expect(menuOn(document.querySelector(".tree")!)).toEqual([]);

  copied.mockRejectedValue(new Error("not allowed"));
  menuOn(document.querySelector(".row")!);
  click("Copy System Path");
  await tick();
  expect(document.querySelector(".notice.bad")!.textContent).toContain("not allowed");
});

it("removes from the vault and adds back", async () => {
  const names = () => [...document.querySelectorAll(".row .name")].map((el) => el.textContent);
  const menuOn = (path: string) => {
    document.querySelector(".menu")?.remove();
    document.querySelector(`.row[title="${path}"]`)!
      .dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    return [...document.querySelectorAll(".menu button")].map((b) => b.textContent);
  };
  await workbench.openFile({ path: "a.md" });
  await workbench.openFile({ path: "x/plan.md", newTab: true });
  documents.find("x/plan.md")!.edited(() => "last words");
  menuOn("x");
  click("Remove from Vault");
  await tick();
  // Saved and closed first.
  expect(vault.files.get("x/plan.md")).toBe("last words");
  expect(tabs()).toEqual(["a"]);
  expect(names()).toEqual(["y", "a", "r.zip"]);

  menuOn("a.md");
  click("Show Removed Items");
  expect(names()).toEqual(["x", "y", "a", "r.zip"]);
  expect(menuOn("x")).toEqual([
    "Add to Vault", "Show in Finder", "Copy Path from Vault Root", "Copy System Path", "Show Only Notes", "Hide Removed Items", "Show Hidden Folders",
  ]);
  click("Show Hidden Folders");
  expect(menuOn(".git")).toEqual(["Copy Path from Vault Root", "Copy System Path", "Show Only Notes", "Hide Removed Items", "Hide Hidden Folders"]);
  click("Hide Hidden Folders");

  click("Undo");
  await tick();
  expect(menuOn("x")).toContain("Remove from Vault");
});

it("shows only notes, and remembers that", async () => {
  const names = () => [...document.querySelectorAll(".row .name")].map((el) => el.textContent);
  const choose = (label: string) => {
    document.querySelector(".tree")!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    click(label);
  };
  vault.writeOutside("main.go", "");
  vault.writeOutside("pic.png", "");
  await tick();
  expect(names()).toEqual(["x", "y", "a", "main.go", "pic.png", "r.zip"]);
  const saved = vi.spyOn(vault, "saveSession");
  choose("Show Only Notes");
  expect(names()).toEqual(["x", "y", "a"]);
  await vi.waitFor(() => expect(saved).toHaveBeenLastCalledWith(expect.objectContaining({ onlyNotes: true })));

  document.body.innerHTML = '<div id="app"></div>';
  vault.info.session = { tabs: [], active: null, onlyNotes: true };
  workbench = new Workbench(document.getElementById("app")!, connectFake(vault), vault, documents, {});
  await workbench.start({ api: vault, documents, workbench }, [tree]);
  await tick();
  expect(names()).toEqual(["x", "y", "a"]);
  choose("Show All Files");
  expect(names()).toEqual(["x", "y", "a", "main.go", "pic.png", "r.zip"]);
});

it("says what a rename or the Trash does to removed items", async () => {
  await vault.setInVault("y/plan.md", false);
  await tick();
  void workbench.run("rename", "a.md");
  await tick();
  document.querySelector<HTMLInputElement>("dialog input")!.value = "b.md";
  click("Rename");
  await tick();
  expect(document.querySelector(".notice .detail")!.textContent).toContain("removed from the vault weren't checked");

  document.querySelector('.row[title="y"]')!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
  click("Move to Trash");
  await tick();
  expect(document.querySelector("dialog")!.textContent).toContain("includes what was removed from the vault: y/plan.md");
});
