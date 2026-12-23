import { describe, type Host } from "../../api";
import type { Documents } from "../../documents";
import { h } from "../../dom";
import { ask, type Feature, notice } from "../../workbench";

let running = false;

/** Asks GitHub for a newer version and installs it. Only ever runs when the user chooses it. */
export async function checkForUpdates(host: Host, documents?: Documents): Promise<void> {
  if (running) return;
  running = true;
  try {
    await update(host, documents);
  } catch (e) {
    notice(`Not updated. ${describe(e)}`, { bad: true });
  } finally {
    running = false;
  }
}

async function update(host: Host, documents?: Documents): Promise<void> {
  /** Installing restarts the app, so every note has to be on disk. */
  const allSaved = async (otherwise: string) => {
    const unsaved = (await documents?.flush()) ?? [];
    if (unsaved.length > 0) notice(`${otherwise} These notes aren't saved: ${unsaved.map((d) => d.path).join(", ")}`, { bad: true });
    return unsaved.length === 0;
  };

  notice("Checking for updates…");
  const { current, preview, previews, newer } = await host.checkUpdate();
  if (!newer) {
    // Newer previews weren't looked for, so this can't say that there are none.
    if (preview && !previews) return notice(`There is no finished version newer than your preview, mdvault ${current}. To look for previews too, turn on Include Preview Versions in the mdvault menu.`);
    return notice(`You are on the latest ${preview ? "preview " : ""}version`, { good: true, detail: `mdvault ${current}` });
  }

  const title = `mdvault ${newer.version}${newer.preview ? ", a preview," : ""} is available`;
  const warning = newer.preview ? ["This version isn't finished and may have problems. Updates only go forward, so you'd keep it until a newer version is out."] : [];
  const body = [`You have ${current}.`, ...warning, ...newer.notes.split("\n").filter((line) => line.trim())];
  const later = { id: "later", label: "Not Now" };
  if (!newer.installable) {
    const answer = await ask({
      title,
      body: [...body, "This copy can't update itself, because it isn't in your Applications folder."],
      buttons: [later, { id: "page", label: "Open Download Page", primary: true }],
    });
    if (answer?.button === "page") await host.openDownloads();
    return;
  }
  const answer = await ask({
    title,
    body: [...body, "mdvault saves your notes and restarts. macOS may ask for your password."],
    buttons: [later, { id: "install", label: "Install and Restart", primary: true }],
  });
  if (answer?.button !== "install") return;
  if (!(await allSaved("Not updated."))) return;
  notice(`Downloading mdvault ${newer.version}…`);
  await host.downloadUpdate();
  // Notes may have been edited during the download, and again while installing.
  if (!(await allSaved("Not updated."))) return;
  await host.installUpdate();
  if (await allSaved(`mdvault ${newer.version} is installed and will be used the next time you open it.`)) await host.restart();
}

/** Shows what changed in each version, newest first. Comes with the app, so it works offline. */
export async function showReleaseNotes(host: Host): Promise<void> {
  const versions = (await host.releaseNotes()).split(/^## /m).slice(1);
  const body = versions.flatMap((version) => {
    const [name, ...lines] = version.trim().split("\n");
    const changes = lines.filter((line) => line.startsWith("- ")).map((line) => h("li", {}, line.slice(2)));
    return [h("h3", {}, name!), h("ul", {}, ...changes)];
  });
  await ask({ title: "Release Notes", body, buttons: [{ id: "close", label: "Close", primary: true }] });
}

export const updates = (host: Host): Feature => ({ documents, workbench }) => {
  workbench.command("release-notes", { run: () => showReleaseNotes(host) });
  workbench.command("check-updates", { run: () => checkForUpdates(host, documents) });
};
