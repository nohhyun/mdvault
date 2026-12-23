import { beforeEach, expect, it, vi } from "vitest";
import type { Host } from "../src/api";
import { connectFake, FakeVault } from "../src/api/fake";
import { Documents } from "../src/documents";
import { checkForUpdates, showReleaseNotes } from "../src/features/updates";

let vault: FakeVault;
let documents: Documents;
let host: Host;
const newer = { version: "0.3.0", preview: false, notes: "- Faster\n- Smaller", installable: true };

beforeEach(() => {
  document.body.innerHTML = "";
  HTMLDialogElement.prototype.showModal ??= function () {};
  vault = new FakeVault({ "a.md": "a" });
  documents = new Documents(vault);
  host = { ...connectFake(vault), checkUpdate: async () => ({ current: "0.2.0", preview: false, previews: false, newer }) };
});

const says = () => document.querySelector(".notices")?.lastElementChild?.textContent ?? "";
async function choose(label: string) {
  await vi.waitFor(() => expect(document.querySelector("dialog")).not.toBeNull());
  [...document.querySelectorAll<HTMLElement>("dialog button")].find((b) => b.textContent === label)!.click();
}

it("says so when there is nothing newer, or GitHub can't be reached", async () => {
  await checkForUpdates(connectFake(vault), documents);
  expect(says()).toContain("You are on the latest version");
  expect(document.querySelector(".notice.good .detail")!.textContent).toBe("mdvault 0.0.0");
  document.querySelector(".notices")!.replaceChildren();
  await checkForUpdates({ ...host, checkUpdate: () => Promise.reject({ code: "other", message: "offline" }) }, documents);
  expect(says()).toContain("offline");
  expect(document.querySelector(".notice.good")).toBeNull();
  expect(vault.calls).toEqual([]);
});

it("does nothing without a yes", async () => {
  const done = checkForUpdates(host, documents);
  await vi.waitFor(() => expect(document.querySelector("dialog")!.textContent).toContain("- Smaller"));
  await choose("Not Now");
  await done;
  expect(vault.calls).toEqual([]);
});

it("saves notes before downloading, before installing and before restarting", async () => {
  const doc = await documents.open("a.md");
  doc.edited(() => "b");
  host.downloadUpdate = async () => (vault.calls.push("download"), doc.edited(() => "c"));
  host.installUpdate = async () => (vault.calls.push("install"), doc.edited(() => "d"));
  const done = checkForUpdates(host, documents);
  await choose("Install and Restart");
  await done;
  expect(vault.calls).toEqual(["save a.md", "download", "save a.md", "install", "save a.md", "restart"]);
  expect(vault.files.get("a.md")).toBe("d");
});

it("stops while a note can't be saved", async () => {
  const doc = await documents.open("a.md");
  vault.failSaves = true;
  doc.edited(() => "b");
  const done = checkForUpdates(host, documents);
  await choose("Install and Restart");
  await done;
  expect(says()).toContain("a.md");
  expect(vault.calls).not.toContain("download update");
  expect(vault.calls).not.toContain("restart");
});

it("does not restart if installing failed", async () => {
  host.installUpdate = () => Promise.reject({ code: "other", message: "declined" });
  const done = checkForUpdates(host, documents);
  await choose("Install and Restart");
  await done;
  expect(says()).toContain("declined");
  expect(vault.calls).toEqual(["download update"]);
});

it("points to the downloads when this copy can't replace itself", async () => {
  host.checkUpdate = async () => ({ current: "0.2.0", preview: false, previews: false, newer: { ...newer, installable: false } });
  const done = checkForUpdates(host);
  await choose("Open Download Page");
  await done;
  expect(vault.calls).toEqual(["open downloads"]);
});

it("says when the new version, or this one, is a preview", async () => {
  host.checkUpdate = async () => ({ current: "0.2.0", preview: false, previews: false, newer: { ...newer, version: "0.3.0-beta.1", preview: true } });
  const done = checkForUpdates(host, documents);
  await vi.waitFor(() => expect(document.querySelector("dialog")!.textContent).toContain("0.3.0-beta.1, a preview, is available"));
  expect(document.querySelector("dialog")!.textContent).toContain("Updates only go forward");
  await choose("Not Now");
  await done;
  // Without looking for previews, it can't say that this is the latest one.
  host.checkUpdate = async () => ({ current: "0.3.0-beta.1", preview: true, previews: false, newer: null });
  await checkForUpdates(host, documents);
  expect(says()).toContain("no finished version newer than your preview, mdvault 0.3.0-beta.1");
  expect(document.querySelector(".notice.good")).toBeNull();
  host.checkUpdate = async () => ({ current: "0.3.0-beta.1", preview: true, previews: true, newer: null });
  await checkForUpdates(host, documents);
  expect(says()).toContain("You are on the latest preview version");
  expect(document.querySelector(".notice.good .detail")!.textContent).toBe("mdvault 0.3.0-beta.1");
});

it("shows the release notes that come with the app", async () => {
  const shown = showReleaseNotes(connectFake(new FakeVault({})));
  await vi.waitFor(() => expect(document.querySelector("dialog")).not.toBeNull());
  expect(document.querySelector("dialog .body")!.textContent).toBe("0.2.0Second0.1.0First");
  document.querySelector<HTMLButtonElement>("dialog button.primary")!.click();
  await shown;
});
