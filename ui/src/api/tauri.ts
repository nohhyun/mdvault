import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Api, Host, VaultEvent, VaultInfo } from "./index";

type Message = { vault: number; event: VaultEvent };

/** Listens before anything is opened, so no event is missed. */
export async function connect(): Promise<Host> {
  const menu: ((id: string) => void)[] = [];
  const failure: ((message: string) => void)[] = [];
  const vaults = new Map<number, ((event: VaultEvent) => void)[]>();
  const early: Message[] = [];
  await Promise.all([
    listen<string>("menu", (e) => menu.forEach((handler) => handler(e.payload))),
    listen<string>("vault-failed", (e) => failure.forEach((handler) => handler(e.payload))),
    listen<Message>("vault", ({ payload }) => {
      const handlers = vaults.get(payload.vault);
      if (handlers) handlers.forEach((handler) => handler(payload.event));
      else early.push(payload);
    }),
  ]);

  return {
    startup: () => invoke("startup"),
    chooseVault: () => invoke("choose_vault"),
    quit: () => invoke("quit"),
    checkUpdate: () => invoke("check_update"),
    downloadUpdate: () => invoke("download_update"),
    installUpdate: () => invoke("install_update"),
    releaseNotes: () => invoke("release_notes"),
    restart: () => invoke("restart"),
    openDownloads: () => invoke("open_external", { url: "https://github.com/nohhyun/mdvault/releases" }),
    onMenu: (handler) => void menu.push(handler),
    onFailure: (handler) => void failure.push(handler),
    vault: (info) => api(info, (handler) => {
      const handlers = vaults.get(info.id);
      if (handlers) return void handlers.push(handler);
      vaults.set(info.id, [handler]);
      early.filter((m) => m.vault === info.id).forEach((m) => handler(m.event));
      early.length = 0;
    }),
  };
}

function api(info: VaultInfo, onEvent: Api["onEvent"]): Api {
  const call = <T>(command: string, args: Record<string, unknown> = {}) =>
    invoke<T>(command, { vaultId: info.id, ...args });
  return {
    info,
    onEvent,
    saveSession: (session) => call("save_session", { session }),
    tree: () => call("tree"),
    otherFiles: (folder) => call("other_files", { folder }),
    setInVault: (item, included) => call("set_in_vault", { item, included }),
    removed: () => call("removed"),
    readNote: (note) => call("read_note", { note }),
    saveNote: (note, text, format, base) => call("save_note", { note, text, format, base }),
    createNote: (note, text) => call("create_note", { note, text }),
    createFolder: (folder) => call("create_folder", { folder }),
    trash: (item) => call("trash", { item }),
    planRename: (from, to) => call("plan_rename", { from, to }),
    applyRename: (plan) => call("apply_rename", { plan }),
    undoRename: () => call("undo_rename"),
    finishRename: () => call("finish_rename"),
    forgetRename: () => call("forget_rename"),
    render: (note, text) => call("render", { note, text }),
    search: (query) => call("search", { query }),
    quickOpen: (query) => call("quick_open", { query }),
    completeLink: (note, query, kind) => call("complete_link", { note, query, kind }),
    pathForLink: (note, target, kind) => call("path_for_link", { note, target, kind }),
    headingLine: (note, heading) => call("heading_line", { note, heading }),
    backlinks: (target) => call("backlinks", { target }),
    openExternal: (url) => invoke("open_external", { url }),
    openFile: (item) => call("open_file", { item }),
    reveal: (item) => call("reveal", { item }),
    print: (title) => invoke("print", { title }),
    exportFiles: (format, title, files) => invoke("export_files", { format, title, files }),
    exportPdf: (title) => invoke("export_pdf", { title }),
    revealExport: () => invoke("reveal_export"),
  };
}
