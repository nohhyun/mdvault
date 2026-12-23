// Runs in the real app for update-test.py, at every launch. Reports through notes in the vault.
(async () => {
  const invoke = (command, args) => window.__TAURI_INTERNALS__.invoke(command, args);
  const inVault = (command, args) => invoke(command, { vaultId: 1, ...args });
  const has = async (note) => (await inVault("tree")).some((e) => e.path === note);
  const write = (note, value) => inVault("create_note", { note, text: JSON.stringify(value) });
  if (await has("report.md")) {
    const tabs = [...document.querySelectorAll(".tab")].map((t) => t.title);
    return write("restarted.md", { tabs });
  }
  const out = {};
  const attempt = async (name, run) => {
    try {
      out[name] = (await run()) ?? "ok";
    } catch (e) {
      out[name] = `refused: ${e.message}`;
    }
  };
  if (await has("interrupt.md")) {
    while (!(await inVault("search", { query: "x" }).catch(() => null))) await new Promise((r) => setTimeout(r, 20));
    const plan = await inVault("plan_rename", { from: "interrupt.md", to: "renamed.md" });
    await inVault("apply_rename", { plan: plan.id });
    // The test runner now makes the record look unfinished.
    while (!(await has("go.md"))) await new Promise((r) => setTimeout(r, 50));
  }
  if (await has("include.md")) {
    await invoke("choose_menu", { id: "include-previews" });
    await new Promise((r) => setTimeout(r, 200));
  }
  await attempt("check", () => invoke("check_update"));
  await attempt("download", () => invoke("download_update"));
  await attempt("install", () => invoke("install_update"));
  if (!out.check?.newer) {
    // What the window says about it.
    await invoke("choose_menu", { id: "check-updates" });
    const last = () => [...document.querySelectorAll(".notice")].at(-1);
    for (const end = Date.now() + 8000; (!last() || last().textContent.startsWith("Checking")) && Date.now() < end;) await new Promise((r) => setTimeout(r, 50));
    out.notice = { good: last()?.classList.contains("good"), text: last()?.textContent };
  }
  await write("report.md", out);
  if (out.install === "ok") await invoke("restart");
})();
