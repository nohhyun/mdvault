import { h } from "../../dom";
import { type Feature, folderOf, title } from "../../workbench";

/** Go to a file by typing part of its name. */
export const switcher: Feature = ({ api, workbench }) => {
  workbench.command("switcher", { keys: "mod+p", run: open });

  function open() {
    if (document.querySelector("dialog.switcher")) return;
    const field = h("input", { type: "text", placeholder: "Go to file", spellcheck: false });
    const list = h("div.choices", { role: "listbox" });
    const dialog = h("dialog.switcher", {}, field, list);
    let paths: string[] = [];
    let at = 0;
    let turn = 0;

    const close = () => dialog.remove();
    const choose = (path: string | undefined, newTab: boolean) => {
      close();
      if (path) void workbench.openFile({ path, newTab });
    };
    const draw = () => {
      list.replaceChildren(...paths.map((path, i) => {
        const el = h("div.choice", {
          role: "option", "aria-selected": i === at, onclick: (e: MouseEvent) => choose(path, e.metaKey),
        }, h("span.name", {}, title(path)), h("span.hint", {}, folderOf(path)));
        if (i === at) queueMicrotask(() => el.scrollIntoView({ block: "nearest" }));
        return el;
      }));
    };
    const update = async () => {
      const mine = ++turn;
      const found = await api.quickOpen(field.value);
      if (mine !== turn) return;
      paths = found;
      at = 0;
      draw();
    };

    field.oninput = () => void update();
    field.onkeydown = (e) => {
      if (e.isComposing) return;
      const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
      if (step && paths.length > 0) {
        at = (at + step + paths.length) % paths.length;
        draw();
      } else if (e.key === "Enter") {
        choose(paths[at], e.metaKey);
      } else {
        return;
      }
      e.preventDefault();
    };
    dialog.oncancel = close;
    dialog.onclick = (e) => e.target === dialog && close();
    document.body.append(dialog);
    dialog.showModal();
    field.focus();
    void update();
  }
};
