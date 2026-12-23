import type { TreeEntry } from "../../api";
import { debounce, h } from "../../dom";
import { baseName, type Feature, folderOf, type MenuItem, some, title } from "../../workbench";

const ROW = 26;
const order = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

interface Row {
  entry: TreeEntry;
  depth: number;
}

/** The folder tree. Only visible rows exist in the page, so its size doesn't matter. */
export const tree: Feature = ({ api, workbench }) => {
  /** By folder, as the core's index knows them. */
  const children = new Map<string, TreeEntry[]>();
  /** What else is in folders that are open: other files, and what isn't part of the vault.
   *  The core only looks for them when asked. */
  const others = new Map<string, TreeEntry[]>();
  /** What to show in a folder, in order. Filled when first needed. */
  const sorted = new Map<string, TreeEntry[]>();
  const expanded = new Set<string>();
  /** The last request for each folder, so that a slow, older answer can't win. */
  const asked = new Map<string, symbol>();
  const shown = { removed: false, hidden: false };
  let rows: Row[] = [];
  let selected: string | null = null;

  const inner = h("div.rows");
  const panel = h("div.tree", { tabIndex: 0, role: "tree" }, inner);
  workbench.addLeftPanel("tree", "Files", panel);

  function content(folder: string): TreeEntry[] {
    let list = sorted.get(folder);
    if (!list) {
      const rank = (e: TreeEntry) => (e.kind === "folder" ? 0 : 1);
      const more = (others.get(folder) ?? []).filter(({ path, out }) =>
        !workbench.files.has(path) && (out === "removed" || out === "hidden" ? shown[out] : !out || !workbench.onlyNotes));
      list = [...(children.get(folder) ?? []), ...more]
        .filter(({ kind }) => !workbench.onlyNotes || kind === "folder" || kind === "markdown");
      list.sort((a, b) => rank(a) - rank(b) || order.compare(baseName(a.path), baseName(b.path)));
      sorted.set(folder, list);
    }
    return list;
  }

  async function lookForOthers(folder: string) {
    const turn = Symbol();
    asked.set(folder, turn);
    // The folder may be gone by now, or can't be read.
    const found = await api.otherFiles(folder).catch(() => []);
    if (asked.get(folder) !== turn) return;
    others.set(folder, found);
    sorted.delete(folder);
    layout();
  }

  function expand(folder: string) {
    if (expanded.has(folder)) return;
    expanded.add(folder);
    void lookForOthers(folder);
  }

  function layout() {
    rows = [];
    const add = (folder: string, depth: number) => {
      for (const entry of content(folder)) {
        rows.push({ entry, depth });
        if (entry.kind === "folder" && expanded.has(entry.path)) add(entry.path, depth + 1);
      }
    };
    add("", 0);
    inner.style.height = `${rows.length * ROW}px`;
    draw();
  }

  function draw() {
    const first = Math.max(0, Math.floor(panel.scrollTop / ROW) - 5);
    const last = Math.min(rows.length, first + Math.ceil((panel.clientHeight || 800) / ROW) + 10);
    inner.replaceChildren(...rows.slice(first, last).map(({ entry, depth }, i) => {
      const folder = entry.kind === "folder";
      const el = h("div.row", { title: entry.path, role: "treeitem" },
        h("span.arrow", {}, folder && entry.out !== "hidden" ? (expanded.has(entry.path) ? "▾" : "▸") : ""),
        h("span.name", {}, entry.kind === "markdown" ? title(entry.path) : baseName(entry.path)));
      if (!entry.downloaded) el.append(h("span.cloud", { title: "In iCloud, not downloaded" }, "☁"));
      el.classList.add(entry.kind);
      el.classList.toggle("out", entry.out !== null);
      el.classList.toggle("selected", entry.path === selected);
      el.style.top = `${(first + i) * ROW}px`;
      el.style.paddingLeft = `${8 + depth * 14}px`;
      el.onclick = (e) => activate(entry, e.metaKey);
      el.oncontextmenu = (e) => menu(e, entry);
      return el;
    }));
  }

  function activate(entry: TreeEntry, newTab = false) {
    selected = entry.path;
    if (entry.kind === "folder" && entry.out !== "hidden") {
      if (!expanded.delete(entry.path)) expand(entry.path);
      layout();
    } else {
      draw();
      if (!entry.out) void workbench.openFile({ path: entry.path, newTab });
    }
  }

  function show(path: string, open = false) {
    selected = path;
    for (let folder = folderOf(path); folder; folder = folderOf(folder)) expand(folder);
    if (open) expand(path);
    layout();
    const at = rows.findIndex((row) => row.entry.path === path) * ROW;
    if (at >= 0 && (at < panel.scrollTop || at > panel.scrollTop + panel.clientHeight - ROW)) {
      panel.scrollTop = at - panel.clientHeight / 2;
      draw();
    }
  }

  function menu(e: MouseEvent, entry?: TreeEntry) {
    const folder = !entry ? "" : entry.kind === "folder" ? entry.path : folderOf(entry.path);
    const items: MenuItem[] = [];
    if (!entry?.out) {
      items.push(
        { label: "New Note", run: () => create("note", folder) },
        { label: "New Folder", run: () => create("folder", folder) },
      );
    }
    if (entry && !entry.out) {
      items.push(
        { label: "Rename or Move…", run: () => workbench.run("rename", entry.path) },
        { label: "Remove from Vault", run: () => removeFromVault(entry.path) },
      );
    } else if (entry && entry.out !== "hidden") {
      items.push({ label: "Add to Vault", run: () => api.setInVault(entry.path, true) });
    }
    if (entry) {
      if (entry.out !== "hidden") items.push({ label: "Show in Finder", run: () => api.reveal(entry.path) });
      items.push(
        { label: "Copy Path from Vault Root", run: () => navigator.clipboard.writeText(entry.path) },
        { label: "Copy System Path", run: () => navigator.clipboard.writeText(`${api.info.root}/${entry.path}`) },
      );
    }
    items.push(
      { label: workbench.onlyNotes ? "Show All Files" : "Show Only Notes", run: toggleNotes, apart: true },
      { label: shown.removed ? "Hide Removed Items" : "Show Removed Items", run: () => toggle("removed") },
      { label: shown.hidden ? "Hide Hidden Folders" : "Show Hidden Folders", run: () => toggle("hidden") },
    );
    if (entry && !entry.out) items.push({ label: "Move to Trash", run: () => remove(entry), apart: true });
    workbench.contextMenu(e, items);
    e.stopPropagation();
  }

  function toggle(what: keyof typeof shown) {
    shown[what] = !shown[what];
    sorted.clear();
    layout();
  }

  function toggleNotes() {
    workbench.onlyNotes = !workbench.onlyNotes;
    sorted.clear();
    layout();
  }

  async function removeFromVault(path: string) {
    if (!(await workbench.closeTabs(path))) return;
    await api.setInVault(path, false);
    workbench.notice("Removed from the vault. Nothing on disk changed.", {
      action: { label: "Undo", run: () => void workbench.run("add-to-vault", path) },
    });
  }

  async function create(what: "note" | "folder", folder: string) {
    const start = folder ? `${folder}/` : "";
    const name = `${start}Untitled`;
    const answer = await workbench.ask({
      title: what === "note" ? "New note" : "New folder",
      input: name,
      select: [start.length, name.length],
      buttons: [{ id: "cancel", label: "Cancel" }, { id: "ok", label: "Create", primary: true }],
    });
    let path = answer?.value.trim();
    if (answer?.button !== "ok" || !path) return;
    if (what === "folder") {
      await api.createFolder(path);
      return;
    }
    if (!/\.md$/i.test(path)) path += ".md";
    await api.createNote(path, "");
    await workbench.refreshTree();
    await workbench.openFile({ path, newTab: true });
  }

  async function remove(entry: TreeEntry) {
    const removed = (await api.removed()).filter((path) => path.startsWith(`${entry.path}/`));
    const body = entry.kind === "folder" ? ["Everything in the folder goes with it."] : [];
    if (removed.length > 0) body.push(`That includes what was removed from the vault: ${some(removed)}`);
    const answer = await workbench.ask({
      title: `Move “${baseName(entry.path)}” to the Trash?`,
      body,
      buttons: [{ id: "cancel", label: "Cancel" }, { id: "ok", label: "Move to Trash", primary: true }],
    });
    if (answer?.button === "ok") await api.trash(entry.path);
  }

  panel.onscroll = draw;
  new ResizeObserver(draw).observe(panel);
  panel.oncontextmenu = (e) => menu(e);
  panel.onkeydown = (e) => {
    const at = rows.findIndex((row) => row.entry.path === selected);
    const entry = rows[at]?.entry;
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) {
      const next = rows[Math.min(rows.length - 1, Math.max(0, at + step))];
      if (next) show(next.entry.path);
    } else if (entry && (e.key === "Enter" || e.key === " ")) {
      activate(entry);
    } else if (entry?.kind === "folder" && e.key === "ArrowRight" && !expanded.has(entry.path)) {
      activate(entry);
    } else if (entry?.kind === "folder" && e.key === "ArrowLeft" && expanded.has(entry.path)) {
      activate(entry);
    } else {
      return;
    }
    e.preventDefault();
  };

  workbench.on("tree", (entries) => {
    children.clear();
    sorted.clear();
    for (const entry of entries) {
      const folder = folderOf(entry.path);
      const siblings = children.get(folder);
      if (siblings) siblings.push(entry);
      else children.set(folder, [entry]);
    }
    layout();
    for (const folder of ["", ...expanded]) void lookForOthers(folder);
  });
  const stale = new Set<string>();
  const lookAgain = debounce(50, () => {
    stale.forEach((folder) => void lookForOthers(folder));
    stale.clear();
  });
  api.onEvent((event) => {
    if (event.type !== "fileChanged" || workbench.files.has(event.path)) return;
    const folder = folderOf(event.path);
    if (folder && !expanded.has(folder)) return;
    stale.add(folder);
    lookAgain();
  });
  workbench.on("active", (path) => path && show(path));
  workbench.on("showInTree", (path) => {
    workbench.showPanel("tree");
    show(path, true);
  });
  workbench.command("add-to-vault", { run: (path) => path && api.setInVault(path, true) });
  workbench.command("new-note", {
    keys: "mod+n",
    run: () => create("note", folderOf(workbench.active ?? "")),
  });
};
