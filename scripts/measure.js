// Browses a vault opened read-only. The report goes out through the session, since
// nothing can be written to the vault.
(async () => {
  const invoke = (command, args) => window.__TAURI_INTERNALS__.invoke(command, { vaultId: 1, ...args });
  const usable = performance.getEntriesByName("usable")[0];
  const out = { usableAt: performance.timeOrigin + usable.startTime, failures: [], unresolved: [], writes: [] };
  while (!(await invoke("search", { query: "a" }).catch(() => null))) await new Promise((r) => setTimeout(r, 20));
  const tree = await invoke("tree");
  const notes = tree.filter((e) => e.kind === "markdown").map((e) => e.path);
  out.entries = tree.length;
  out.notes = notes.length;
  out.notDownloaded = tree.filter((e) => !e.downloaded).length;
  let slowest = 0;
  for (const note of notes.slice(0, 200)) {
    try {
      const start = performance.now();
      const { text, editable } = await invoke("read_note", { note });
      const html = await invoke("render", { note, text });
      slowest = Math.max(slowest, performance.now() - start);
      if (!editable) out.failures.push(`${note}: not UTF-8`);
      const page = new DOMParser().parseFromString(html, "text/html");
      for (const link of page.querySelectorAll("a.unresolved")) out.unresolved.push(`${note} -> ${link.dataset.path}`);
    } catch (e) {
      out.failures.push(`${note}: ${e.message}`);
    }
  }
  out.slowestOpenMs = Math.round(slowest * 10) / 10;
  const attempts = {
    create_note: { note: "x.md", text: "" }, create_folder: { folder: "x" }, trash: { item: notes[0] },
    plan_rename: { from: notes[0], to: "x.md" }, undo_rename: {},
    save_note: { note: notes[0], text: "x", format: { bom: false, crlf: false }, base: (await invoke("read_note", { note: notes[0] })).hash },
  };
  for (const [command, args] of Object.entries(attempts)) {
    await invoke(command, args).then(() => out.writes.push(command), () => {});
  }
  const wide = notes.find((n) => n.endsWith("plan.md")) ?? notes[0];
  document.dispatchEvent(new KeyboardEvent("keydown", { key: "p", metaKey: true, bubbles: true }));
  await new Promise((r) => setTimeout(r, 200));
  const field = document.querySelector("dialog.switcher input");
  field.value = wide;
  field.dispatchEvent(new Event("input"));
  await new Promise((r) => setTimeout(r, 300));
  field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  await new Promise((r) => setTimeout(r, 700));
  await invoke("save_session", { session: { tabs: [JSON.stringify(out)], active: null, mode: "split" } });
})();
