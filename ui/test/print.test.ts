import { beforeEach, expect, it, vi } from "vitest";
import { connectFake, FakeVault } from "../src/api/fake";
import { Documents } from "../src/documents";
import { markdown } from "../src/viewers/markdown";
import { keepHeadings } from "../src/viewers/markdown/print";
import { Workbench } from "../src/workbench";

beforeEach(() => {
  document.body.innerHTML = '<div id="app"></div>';
});

it("prints the current text, even if it isn't saved, and replaces the sheet of the last one", async () => {
  const vault = new FakeVault({ "x/a.md": "one", "b.md": "two" });
  const documents = new Documents(vault);
  const workbench = new Workbench(document.getElementById("app")!, connectFake(vault), vault, documents, { md: async () => markdown });
  await workbench.start({ api: vault, documents, workbench }, []);
  await workbench.run("print");
  expect(vault.calls).toEqual([]);
  await workbench.openFile({ path: "x/a.md" });
  documents.find("x/a.md")!.edited(() => "edited");
  await workbench.run("print");
  expect(vault.calls.filter((c) => c.startsWith("print"))).toEqual(["print a"]);
  expect(document.querySelector(".sheet")!.textContent).toBe("edited");
  await workbench.openFile({ path: "b.md" });
  await workbench.run("print");
  await vi.waitFor(() => expect([...document.querySelectorAll(".sheet")].map((s) => s.textContent)).toEqual(["two"]));
});

it("keeps headings with what follows", () => {
  const sheet = document.createElement("article");
  sheet.innerHTML = "<p>0</p><div><h1>1</h1></div><div><h2>2</h2></div><p>3</p><p>4</p><h2>5</h2><ul><li>6</li></ul><h2>7</h2>";
  keepHeadings(sheet);
  expect([...sheet.children].map((el) => `${el.className}:${el.textContent}`)).toEqual([":0", "keep:123", ":4", "keep before-long:5", ":6", "keep:7"]);
});
