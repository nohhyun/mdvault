// Drives the real window on a throwaway vault. Results are written to `smoke-report.md`.
(async () => {
  const report = [];
  const invoke = (command, args) => window.__TAURI_INTERNALS__.invoke(command, args);
  const wait = (ms) => new Promise((done) => setTimeout(done, ms));
  const $ = (selector) => document.querySelector(selector);
  const until = async (what, test, ms = 5000) => {
    for (const end = performance.now() + ms; performance.now() < end; await wait(20)) {
      const value = await test();
      if (value) return value;
    }
    throw new Error(`timed out: ${what}`);
  };
  const step = async (name, run) => {
    const start = performance.now();
    try {
      const detail = await run();
      report.push(`ok ${name} (${Math.round(performance.now() - start)} ms)${detail ? `: ${detail}` : ""}`);
    } catch (e) {
      report.push(`FAILED ${name}: ${e.message ?? JSON.stringify(e)}`);
    }
  };
  const key = (key, more = {}) =>
    document.dispatchEvent(new KeyboardEvent("keydown", { key, metaKey: true, bubbles: true, cancelable: true, ...more }));
  const button = (label) => [...document.querySelectorAll("button")].findLast((b) => b.textContent === label);
  const vaultId = 1;
  const read = async (note) => (await invoke("read_note", { vaultId, note })).text;
  const goTo = async (query) => {
    key("p");
    const field = await until("switcher", () => $("dialog.switcher input"));
    field.value = query;
    field.dispatchEvent(new Event("input"));
    await until(`choice for ${query}`, () => $(".choice")?.textContent.includes(query));
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await until(`${query} open`, () => $('.tab[aria-selected="true"]')?.textContent.includes(query) && $(".cm-content"));
  };
  const type = (text) => {
    $(".cm-content").focus();
    document.execCommand("insertText", false, text);
  };

  await step("tree is shown", () => until("rows", () => document.querySelectorAll(".row").length > 5 && `${$(".rows").childElementCount} rows drawn`));
  await step("index is ready", () => until("ready", async () => (await invoke("search", { vaultId, query: "a" }))?.notes.length > 0));
  await invoke("create_note", { vaultId, note: "smoke/one.md", text: "" });
  await invoke("create_note", { vaultId, note: "smoke/two.md", text: "# Two\n\n[to one](one.md)\n\n![pic](pic.png)\n\n```js\nconst a = 1;\n```\n\n| a | b |\n|--|--:|\n| x | 1 |\n\n![web](https://example.com/x.png)\n" });
  await step("open from the switcher", () => goTo("two"));
  await step("preview renders", () => until("table", () => $(".preview td")?.textContent === "x"));
  await step("local image loads", () => until("image", () => $(".preview img")?.naturalWidth > 0 && `${$(".preview img").naturalWidth} px`));
  await step("web image is blocked", () => {
    if (!$(".blocked-image") || document.querySelectorAll(".preview img").length !== 1) throw new Error("not blocked");
  });
  await step("code is highlighted", () => until("keyword", () => $(".preview .tok-keyword")?.textContent === "const"));
  await step("link opens a note", async () => {
    $(".preview a.internal").click();
    await until("one", () => $('.tab[aria-selected="true"]').textContent.includes("one"));
  });
  await step("typing is saved", async () => {
    await until("empty editor", () => $(".cm-content")?.textContent === "");
    type("typed 여행 text");
    await until("saved", async () => (await read("smoke/one.md")) === "typed 여행 text");
  });
  await step("link completion", async () => {
    type("\n[x](tw");
    const option = await until("suggestions", () => $(".cm-tooltip-autocomplete li"));
    const label = option.textContent;
    await wait(100);
    $(".cm-content").dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", keyCode: 13, bubbles: true, cancelable: true }));
    await until("saved link", async () => (await read("smoke/one.md")).endsWith("[x](two.md)"));
    return label;
  });
  await step("backlinks", async () => {
    key("b", { shiftKey: true });
    await until("backlink", () => $(".backlinks .result")?.textContent.includes("to one"));
  });
  await step("rename updates links", async () => {
    const plan = await invoke("plan_rename", { vaultId, from: "smoke/one.md", to: "smoke/moved/uno.md" });
    await invoke("apply_rename", { vaultId, plan: plan.id });
    if (!(await read("smoke/two.md")).includes("[to one](moved/uno.md)")) throw new Error("two.md not updated");
    if (!(await read("smoke/moved/uno.md")).endsWith("[x](../two.md)")) throw new Error("moved note not updated");
    await until("tab follows", () => $('.tab[aria-selected="true"]').title === "smoke/moved/uno.md");
    await until("editor follows", () => $(".cm-content").textContent.includes("../two.md"));
  });
  await step("conflict is offered", async () => {
    type("mine ");
    // The test runner overwrites the file when it sees this note.
    await invoke("create_note", { vaultId, note: "smoke/please-change.md", text: "" });
    const end = performance.now() + 4000;
    while ($(".conflict").hidden && performance.now() < end) {
      type("m");
      await wait(100);
    }
    if ($(".conflict").hidden) throw new Error("no conflict bar");
    if ((await read("smoke/moved/uno.md")) !== "theirs") throw new Error("disk version overwritten");
    button("Save Both").click();
    await until("resolved", () => $(".conflict").hidden && $(".cm-content").textContent === "theirs");
  });
  await step("search", async () => {
    key("f", { shiftKey: true });
    const field = $(".search input");
    field.value = "theirs";
    field.dispatchEvent(new Event("input"));
    await until("result", () => $(".result mark")?.textContent === "theirs");
  });
  await step("escaping the vault is refused", async () => {
    for (const note of ["../outside.md", "/etc/hosts", ".obsidian/app.json"]) {
      const text = await invoke("read_note", { vaultId, note }).catch(() => null);
      if (text) throw new Error(`could read ${note}`);
    }
    for (const path of ["1/%2e%2e/%2e%2e/etc/hosts", "1/smoke/two.md", "2/smoke/pic.png"]) {
      const image = new Image();
      const loaded = await new Promise((done) => {
        image.onload = () => done(true);
        image.onerror = () => done(false);
        image.src = `vault://localhost/${path}`;
      });
      if (loaded) throw new Error(`could load ${path}`);
    }
  });
  await step("the network is out of reach", async () => {
    const blocked = await fetch("https://example.com/").then(() => false, () => true);
    if (!blocked) throw new Error("fetch worked");
  });
  await invoke("create_note", { vaultId, note: "smoke-report.md", text: `${report.join("\n")}\n` });
})();
