import { describe, type Host, type VaultInfo } from "./api";
import { Documents } from "./documents";
import { h } from "./dom";
import { backlinks } from "./features/backlinks";
import { conflicts } from "./features/conflicts";
import { rename } from "./features/rename";
import { search } from "./features/search";
import { switcher } from "./features/switcher";
import { tree } from "./features/tree";
import { checkForUpdates, showReleaseNotes, updates } from "./features/updates";
import { type Feature, type ViewerFactory, Workbench } from "./workbench";

// The one place that knows which features and viewers exist.
const features: Feature[] = [tree, search, switcher, backlinks, rename, conflicts];
const viewers: Record<string, () => Promise<ViewerFactory>> = {
  md: async () => (await import("./viewers/markdown")).markdown,
  // Later: jpg, png, heic, pdf, html.
};

const root = document.getElementById("app")!;

async function connect(): Promise<Host> {
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
    const { connectFake, FakeVault, sample } = await import("./api/fake");
    // `#welcome.md` opens that note right away.
    const active = decodeURIComponent(location.hash.slice(1)) || null;
    const session = { tabs: active ? [active] : [], active, onlyNotes: false };
    return connectFake(new FakeVault(sample, { session }));
  }
  return (await import("./api/tauri")).connect();
}

let workbench: Workbench | null = null;

async function open(host: Host, info: VaultInfo): Promise<void> {
  const api = host.vault(info);
  const documents = new Documents(api);
  workbench = new Workbench(root, host, api, documents, viewers);
  workbench.command("open-vault", { keys: "mod+o", run: () => choose(host, documents) });
  const count = workbench.statusItem();
  api.onEvent((event) => {
    if (event.type !== "ready") return;
    const { notes, skipped, unreadable } = event;
    count.textContent = [
      `${notes} notes`,
      ...(skipped > 0 ? [`${skipped} not indexed`] : []),
      ...(unreadable > 0 ? [`${unreadable} folder${unreadable === 1 ? "" : "s"} can't be read`] : []),
    ].join(" · ");
  });
  if (!info.ready) count.textContent = "Indexing…";
  document.title = info.name;
  await workbench.start({ api, documents, workbench }, [...features, updates(host)]);
  if (info.choicesProblem) {
    workbench.notice("What was removed from this vault is part of it again, as the list can't be read.", {
      bad: true, detail: info.choicesProblem,
    });
  }
  // Measured by scripts/measure.py.
  performance.mark("usable");
}

async function choose(host: Host, documents?: Documents): Promise<void> {
  if (documents && (await documents.flush()).length > 0) {
    throw new Error("Resolve unsaved notes before opening another vault.");
  }
  const info = await host.chooseVault();
  if (!info) return;
  // A fresh page is the simplest way to leave nothing of the old vault behind.
  if (documents) location.reload();
  else await open(host, info);
}

function welcome(host: Host): void {
  root.replaceChildren(h("div.welcome", {},
    h("h1", {}, "mdvault"),
    h("p", {}, "Open a folder of Markdown notes. Your files stay as they are."),
    h("button.primary", { onclick: () => void choose(host) }, "Open Vault…")));
}

async function start(): Promise<void> {
  const host = await connect();
  host.onMenu((id) => {
    if (workbench) void workbench.run(id);
    else if (id === "quit") void host.quit();
    else if (id === "open-vault") void choose(host);
    else if (id === "check-updates") void checkForUpdates(host);
    else if (id === "release-notes") void showReleaseNotes(host);
  });
  host.onFailure((message) => workbench?.notice(message, { bad: true }));
  const info = await host.startup();
  if (info) await open(host, info);
  else welcome(host);
}

start().catch((e) => root.replaceChildren(h("p.empty", {}, describe(e))));
