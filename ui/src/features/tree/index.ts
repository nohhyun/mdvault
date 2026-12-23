import type { TreeEntry } from "../../api";
import { h } from "../../dom";
import { baseName, type Feature, folderOf, title } from "../../workbench";

const ROW = 26;
const order = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

interface Row {
  entry: TreeEntry;
  depth: number;
}

/** The folder tree. Only visible rows exist in the page, so its size doesn't matter. */
export const tree: Feature = ({ api, workbench }) => {
  const children = new Map<string, TreeEntry[]>();
  const expanded = new Set<string>();
  let rows: Row[] = [];
  let selected: string | null = null;

  const inner = h("div.rows");
  const panel = h("div.tree", { tabIndex: 0, role: "tree" }, inner);
  workbench.addLeftPanel("tree", "Files", panel);

  function layout() {
    rows = [];
    const add = (folder: string, depth: number) => {
      for (const entry of children.get(folder) ?? []) {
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
        h("span.arrow", {}, folder ? (expanded.has(entry.path) ? "▾" : "▸") : ""),
        h("span.name", {}, entry.kind === "markdown" ? title(entry.path) : baseName(entry.path)));
      if (!entry.downloaded) el.append(h("span.cloud", { title: "In iCloud, not downloaded" }, "☁"));
      el.classList.add(entry.kind);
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
    if (entry.kind === "folder") {
      if (!expanded.delete(entry.path)) expanded.add(entry.path);
      layout();
    } else {
      draw();
      void workbench.openFile({ path: entry.path, newTab });
    }
  }

  function show(path: string, open = false) {
    selected = path;
    for (let folder = folderOf(path); folder; folder = folderOf(folder)) expanded.add(folder);
    if (open) expanded.add(path);
    layout();
    const at = rows.findIndex((row) => row.entry.path === path) * ROW;
    if (at >= 0 && (at < panel.scrollTop || at > panel.scrollTop + panel.clientHeight - ROW)) {
      panel.scrollTop = at - panel.clientHeight / 2;
      draw();
    }
  }

  function menu(e: MouseEvent, entry?: TreeEntry) {
    const folder = !entry ? "" : entry.kind === "folder" ? entry.path : folderOf(entry.path);
    const items = [
      { label: "New Note", run: () => create("note", folder) },
      { label: "New Folder", run: () => create("folder", folder) },
    ];
    if (entry) {
      items.push(
        { label: "Rename or Move…", run: () => workbench.run("rename", entry.path) },
        { label: "Show in Finder", run: () => api.reveal(entry.path) },
        { label: "Copy Path from Vault Root", run: () => navigator.clipboard.writeText(entry.path) },
        { label: "Copy System Path", run: () => navigator.clipboard.writeText(`${api.info.root}/${entry.path}`) },
        { label: "Move to Trash", run: () => remove(entry) },
      );
    }
    workbench.contextMenu(e, items);
    e.stopPropagation();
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
    const answer = await workbench.ask({
      title: `Move “${baseName(entry.path)}” to the Trash?`,
      body: entry.kind === "folder" ? ["Everything in the folder goes with it."] : [],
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
    for (const entry of entries) {
      const folder = folderOf(entry.path);
      const siblings = children.get(folder);
      if (siblings) siblings.push(entry);
      else children.set(folder, [entry]);
    }
    const rank = (e: TreeEntry) => (e.kind === "folder" ? 0 : 1);
    for (const list of children.values()) {
      list.sort((a, b) => rank(a) - rank(b) || order.compare(baseName(a.path), baseName(b.path)));
    }
    layout();
  });
  workbench.on("active", (path) => path && show(path));
  workbench.on("showInTree", (path) => {
    workbench.showPanel("tree");
    show(path, true);
  });
  workbench.command("new-note", {
    keys: "mod+n",
    run: () => create("note", folderOf(workbench.active ?? "")),
  });
};
