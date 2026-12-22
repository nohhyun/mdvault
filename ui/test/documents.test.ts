import { beforeEach, describe, expect, it, vi } from "vitest";
import { FakeVault } from "../src/api/fake";
import { type Doc, Documents } from "../src/documents";

let vault: FakeVault;
let documents: Documents;
let doc: Doc;

beforeEach(async () => {
  vi.useFakeTimers();
  vault = new FakeVault({ "a.md": "one", "dir/b.md": "b" });
  documents = new Documents(vault);
  doc = await documents.open("a.md");
});

const type = (text: string) => doc.edited(() => text);
const settle = () => vi.advanceTimersByTimeAsync(1000);

describe("autosave", () => {
  it("saves once typing pauses", async () => {
    type("two");
    await vi.advanceTimersByTimeAsync(300);
    type("three");
    await vi.advanceTimersByTimeAsync(300);
    expect(vault.files.get("a.md")).toBe("one");
    await settle();
    expect(vault.files.get("a.md")).toBe("three");
    expect(vault.calls).toEqual(["save a.md"]);
    expect(doc.status).toBe("clean");
  });

  it("notices edits made during a save", async () => {
    vault.beforeSave = async () => {
      vault.beforeSave = async () => {};
      type("three");
    };
    type("two");
    await doc.save();
    expect(doc.unsaved).toBe(true);
    await settle();
    expect(vault.files.get("a.md")).toBe("three");
  });

  it("keeps trying after a failure", async () => {
    vault.failSaves = true;
    type("two");
    await settle();
    expect([doc.status, doc.error]).toEqual(["failed", "disk full"]);
    vault.failSaves = false;
    await vi.advanceTimersByTimeAsync(6000);
    expect(vault.files.get("a.md")).toBe("two");
  });

  it("finishes saving a document that was closed", async () => {
    type("two");
    documents.release(doc);
    await settle();
    expect(vault.files.get("a.md")).toBe("two");
    expect(documents.find("a.md")).toBeUndefined();
  });
});

describe("changes on disk", () => {
  it("shows them when there are no edits", async () => {
    const replaced = vi.fn();
    doc.on("replaced", replaced);
    vault.writeOutside("a.md", "theirs");
    await settle();
    expect(replaced).toHaveBeenCalledWith("theirs");
    expect(doc.text).toBe("theirs");
  });

  it("never overwrites either version on a conflict", async () => {
    type("mine");
    vault.writeOutside("a.md", "theirs");
    await settle();
    type("mine too");
    await settle();
    await documents.flush();
    expect(doc.status).toBe("conflict");
    expect([doc.text, vault.files.get("a.md")]).toEqual(["mine too", "theirs"]);
  });

  it("finds a conflict even if no event arrives", async () => {
    type("mine");
    vault.files.set("a.md", "theirs");
    await settle();
    expect(doc.status).toBe("conflict");
    expect(vault.files.get("a.md")).toBe("theirs");
  });

  it("sees an edit made while the disk was being read", async () => {
    const read = vault.readNote.bind(vault);
    vault.readNote = async (path) => {
      const note = await read(path);
      type("mine");
      return note;
    };
    vault.writeOutside("a.md", "theirs");
    await vi.advanceTimersByTimeAsync(10);
    expect(doc.status).toBe("conflict");
    expect(doc.text).toBe("mine");
  });

  it("waits for input in progress", async () => {
    let composing = true;
    doc.busy = () => composing;
    vault.writeOutside("a.md", "theirs");
    await settle();
    expect(doc.text).toBe("one");
    composing = false;
    await settle();
    expect(doc.text).toBe("theirs");
  });

  it.each([
    ["keepMine", "mine", { "a.md": "mine" }],
    ["useDisk", "theirs", { "a.md": "theirs" }],
    ["saveBoth", "theirs", { "a.md": "theirs", "a (conflict 2026-12-21 0905).md": "mine" }],
  ] as const)("can be resolved with %s", async (how, text, files) => {
    vi.setSystemTime(new Date(2026, 11, 21, 9, 5));
    type("mine");
    vault.writeOutside("a.md", "theirs");
    await settle();
    await doc[how]();
    await settle();
    expect(doc.status).toBe("clean");
    expect(doc.text).toBe(text);
    expect(Object.fromEntries(vault.files)).toEqual({ "dir/b.md": "b", ...files });
  });

  it("keeps the text of a deleted note", async () => {
    type("mine");
    vault.writeOutside("a.md", null);
    await settle();
    expect(doc.status).toBe("missing");
    expect(vault.files.has("a.md")).toBe(false);
    await doc.restore();
    expect(vault.files.get("a.md")).toBe("mine");
    expect(doc.status).toBe("clean");
  });

  it("keeps unsaved text even when nothing shows it", async () => {
    type("mine");
    vault.writeOutside("a.md", "theirs");
    await settle();
    documents.release(doc);
    await settle();
    expect((await documents.open("a.md")).text).toBe("mine");
    expect(await documents.flush()).toEqual([doc]);
  });
});

it("follows a rename, even with an edit under way", async () => {
  const b = await documents.open("dir/b.md");
  vault.beforeSave = async () => {
    vault.beforeSave = async () => {};
    vault.files.delete("dir/b.md");
    vault.files.set("new/b.md", "b");
  };
  b.edited(() => "b2");
  await b.save();
  expect(b.status).toBe("missing");
  vault.emit({ type: "renamed", from: "dir", to: "new" });
  await settle();
  expect([b.path, b.status, vault.files.get("new/b.md")]).toEqual(["new/b.md", "clean", "b2"]);
});
