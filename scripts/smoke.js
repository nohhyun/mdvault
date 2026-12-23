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
    await until(`${query} open`, () => $('.tab[aria-selected="true"]')?.textContent.includes(query) && $(".doc-bar"));
  };
  const showing = () => ($(".viewer").dataset.show);
  const type = (text) => {
    $(".cm-content").focus();
    document.execCommand("insertText", false, text);
  };

  await step("tree is shown", () => until("rows", () => document.querySelectorAll(".row").length > 5 && `${$(".rows").childElementCount} rows drawn`));
  await step("index is ready", () => until("ready", async () => (await invoke("search", { vaultId, query: "a" }))?.notes.length > 0));
  await invoke("create_note", { vaultId, note: "smoke/one.md", text: "" });
  await invoke("create_note", { vaultId, note: "smoke/two.md", text: "# Two\n\n[to one](one.md)\n\n![pic](pic.png)\n\n```js\nconst a = 1;\n```\n\n| a | b |\n|--|--:|\n| x | 1 |\n\n![web](https://example.com/x.png)\n" });
  await step("open from the switcher", () => goTo("two"));
  await step("opens formatted, without an editor", () => {
    if (showing() !== "formatted" || $(".cm-editor")) throw new Error("editor is there");
    const edit = $(".edit").getBoundingClientRect();
    const pane = $(".pane").getBoundingClientRect();
    if (edit.left - pane.left > 20 || edit.top - pane.top > 20) throw new Error("button isn't top left");
  });
  await step("preview renders", () => until("table", () => $(".preview td")?.textContent === "x"));
  await step("local image loads", () => until("image", () => $(".preview img")?.naturalWidth > 0 && `${$(".preview img").naturalWidth} px`));
  await step("web image is blocked", () => {
    if (!$(".blocked-image") || document.querySelectorAll(".preview img").length !== 1) throw new Error("not blocked");
  });
  await step("code is highlighted", () => until("keyword", () => $(".preview .tok-keyword")?.textContent === "const"));
  await step("diagrams are drawn", async () => {
    await invoke("create_note", { vaultId, note: "smoke/drawn.md", text: "# Drawn\n\n```mermaid\nflowchart LR\n  A[여행] --> B\n```\n\n```mermaid\nflowchart LR\n  A[oops\n```\n" });
    await until("listed", async () => (await invoke("tree", { vaultId })).some((e) => e.path === "smoke/drawn.md"));
    await goTo("drawn");
    await until("drawing", () => $(".preview .diagram svg")?.textContent.includes("여행"));
    await until("mistake", () => $(".preview pre[data-problem]")?.textContent.includes("A[oops"));
    await goTo("two");
    await until("two again", () => $(".preview .tok-keyword"));
  });
  await step("find in the formatted note", async () => {
    key("f");
    const field = $(".find input");
    field.value = "to one";
    field.dispatchEvent(new Event("input"));
    if ($(".find .hint").textContent !== "1 of 1") throw new Error($(".find .hint").textContent);
    if (CSS.highlights.get("found")?.size !== 1) throw new Error("not painted");
    if (showing() !== "formatted") throw new Error("left the formatted view");
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  });
  await step("Edit shows only the source, Done only the note", async () => {
    $(".edit").click();
    await until("source", () => $(".cm-content")?.textContent.includes("[to one](one.md)"));
    if ($(".preview").offsetHeight || !$(".source").offsetHeight) throw new Error("wrong side");
    $(".edit").click();
    if (!$(".preview").offsetHeight || $(".source").offsetHeight) throw new Error("wrong side after Done");
  });
  await step("keeps the place between the two", async () => {
    const text = Array.from({ length: 400 }, (_, i) => `Paragraph ${i} ${"word ".repeat(i % 60)}`).join("\n\n");
    await invoke("create_note", { vaultId, note: "smoke/long.md", text });
    await until("listed", async () => (await invoke("tree", { vaultId })).some((e) => e.path === "smoke/long.md"));
    await goTo("long");
    await until("rendered", () => $(".preview").scrollHeight > 5000);
    await wait(200);
    const top = (selector, box) => {
      const edge = $(box).getBoundingClientRect().top;
      const line = [...document.querySelectorAll(selector)].find((e) => e.textContent.startsWith("Paragraph") && e.getBoundingClientRect().bottom > edge + 5);
      return Number(/\d+/.exec(line.textContent)[0]);
    };
    $(".preview").scrollTop = $(".preview").scrollHeight / 2;
    await wait(200);
    const read = top(".preview p", ".preview");
    $(".edit").click();
    await wait(300);
    const edited = top(".cm-line", ".cm-scroller");
    $(".cm-scroller").scrollTop += 3000;
    await wait(300);
    const further = top(".cm-line", ".cm-scroller");
    $(".edit").click();
    await wait(300);
    const back = top(".preview p", ".preview");
    $(".edit").click();
    await wait(300);
    const again = top(".cm-line", ".cm-scroller");
    $(".edit").click();
    const all = `${read} -> ${edited}, ${further} -> ${back} -> ${again}`;
    if (Math.abs(read - edited) > 2 || Math.abs(further - back) > 1 || again !== further || further <= edited) throw new Error(all);
    await goTo("two");
    await until("two again", () => $(".preview a.internal"));
    return all;
  });
  const loaded = () => document.querySelector('link[href*="katex"]') || [...document.fonts].some((f) => f.family.includes("KaTeX"));
  await step("nothing for math is loaded without math", () => {
    if (loaded()) throw new Error("KaTeX is there");
  });
  await step("formulas are typeset, and the place stays", async () => {
    const text = Array.from({ length: 80 }, (_, i) => `Paragraph ${i} costs $5-$10\n\n$$\\sum_{n=0}^{${i}} \\frac{x^n}{n!}$$`).join("\n\n");
    await invoke("create_note", { vaultId, note: "smoke/math.md", text: `${text}\n\n$\\nope$\n` });
    await until("listed", async () => (await invoke("search", { vaultId, query: "Paragraph 60 costs" }))?.notes.length > 0);
    key("f", { shiftKey: true });
    const field = await until("search", () => $(".search input"));
    field.value = "Paragraph 60 costs";
    field.dispatchEvent(new Event("input"));
    (await until("result", () => $(".result mark") && $(".result"))).click();
    await until("typeset", () => document.querySelectorAll(".preview .katex-display").length === 80);
    const wanted = () => [...document.querySelectorAll(".preview p")].find((p) => p.textContent.startsWith("Paragraph 60")).getBoundingClientRect().top - $(".preview").getBoundingClientRect().top;
    await wait(200);
    const first = wanted();
    const height = $(".preview").scrollHeight;
    if (!loaded()) throw new Error("the step before this can't tell whether KaTeX is loaded");
    // With another note in the vault, this one is rendered again.
    await invoke("create_note", { vaultId, note: "smoke/other.md", text: "" });
    await wait(500);
    if (Math.abs(first) > 30 || Math.abs(wanted() - first) > 1) throw new Error(`${first} -> ${wanted()}`);
    if (![...document.fonts].some((f) => f.family.includes("KaTeX_Main") && f.status === "loaded")) throw new Error("no fonts");
    if (!getComputedStyle($("[data-problem]"), "::after").content.includes("Undefined control sequence")) throw new Error("no message");
    if (document.querySelectorAll(".preview .math").length !== 81) throw new Error("amounts are formulas");
    await goTo("two");
    await until("two again", () => $(".preview a.internal"));
    return `${Math.round(first)} px from the top, ${height} px high`;
  });
  await step("the place stays inside a long table at the end", async () => {
    const nodes = Array.from({ length: 12 }, (_, i) => `  t${i} --> t${i + 1}`).join("\n");
    const rows = Array.from({ length: 150 }, (_, i) => `| Row ${i} | $\\frac{${i}}{x^2}$ |`).join("\n");
    await invoke("create_note", { vaultId, note: "smoke/table.md", text: `# Table\n\n\`\`\`mermaid\nflowchart TD\n${nodes}\n\`\`\`\n\n| A | B |\n|--|--|\n${rows}\n` });
    await until("listed", async () => (await invoke("tree", { vaultId })).some((e) => e.path === "smoke/table.md"));
    const place = () => {
      const edge = $(".preview").getBoundingClientRect().top;
      const row = [...document.querySelectorAll(".preview tr")].find((tr) => tr.getBoundingClientRect().bottom > edge + 1);
      return Number(/\d+/.exec(row.textContent)?.[0] ?? -1) - (row.getBoundingClientRect().top - edge) / row.offsetHeight;
    };
    // Scrolls before the diagram above is drawn.
    let start;
    new MutationObserver((_, observer) => {
      if (document.querySelectorAll(".preview tr").length < 150) return;
      observer.disconnect();
      if ($(".preview svg")) return;
      // Newer versions of WebKit hold the page by themselves, older ones don't.
      $(".preview").style.overflowAnchor = "none";
      $(".preview").scrollTop = $(".preview").scrollHeight / 2;
      start = place();
    }).observe($("#app"), { childList: true, subtree: true });
    await goTo("table");
    await until("drawing", () => $(".preview .diagram svg"));
    const drawn = place();
    // With another note in the vault, this one is rendered again.
    for (let i = 0; i < 5; i++) {
      await invoke("create_note", { vaultId, note: `smoke/another-${i}.md`, text: "" });
      await wait(400);
    }
    const all = `row ${start?.toFixed(1)} -> ${drawn.toFixed(1)} -> ${place().toFixed(1)}`;
    if (!(Math.abs(start - drawn) < 0.1 && Math.abs(place() - drawn) < 0.1)) throw new Error(all);
    await goTo("two");
    await until("two again", () => $(".preview a.internal"));
    return all;
  });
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
  await step("other files are listed, and their links kept", async () => {
    const row = (path) => until(path, () => $(`.row[title="${path}"]`));
    await invoke("create_note", { vaultId, note: "smoke/extra.docx", text: "" });
    await row("smoke/extra.docx");
    await invoke("create_note", { vaultId, note: "smoke/links.md", text: "[[extra.docx]]" });
    const plan = await invoke("plan_rename", { vaultId, from: "smoke/extra.docx", to: "smoke/more.docx" });
    await invoke("apply_rename", { vaultId, plan: plan.id });
    if ((await read("smoke/links.md")) !== "[[more.docx]]") throw new Error("links.md not updated");
    await row("smoke/more.docx");
    if ($('.row[title="smoke/extra.docx"]')) throw new Error("the old name is still there");
  });
  await step("removes from the vault, and a link adds back", async () => {
    await invoke("create_note", { vaultId, note: "smoke/old/gone.md", text: "" });
    await invoke("set_in_vault", { vaultId, item: "smoke/old", included: false });
    const html = await invoke("render", { vaultId, note: "smoke/links.md", text: "[g](old/gone.md)" });
    if (!html.includes('class="removed"')) throw new Error(html);
    await until("no longer in the tree", () => !$('.row[title="smoke/old"]'));
    await invoke("set_in_vault", { vaultId, item: "smoke/old/gone.md", included: true });
    await until("shown in a removed folder", () => $('.row.out[title="smoke/old"]'));
    await invoke("set_in_vault", { vaultId, item: "smoke/old", included: true });
    await until("back", () => $('.row:not(.out)[title="smoke/old"]'));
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
  await step("print", async () => {
    await goTo("two");
    await until("formatted", () => $(".preview td"));
    key("p", { shiftKey: true });
    await until("sheet", () => $(".sheet td") && $(".sheet img").naturalWidth > 0);
    // The page takes on the print styles for a moment.
    await until("hidden on screen", () => !$(".sheet").offsetHeight && $("#app").offsetHeight);
    // The test runner looks at the file.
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
