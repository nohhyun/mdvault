import { h } from "../dom";

export interface Question {
  title: string;
  /** Paragraphs, or elements of your own. */
  body?: (string | HTMLElement)[];
  /** Adds a text field with this value. */
  input?: string;
  /** Part of the input to select. */
  select?: [number, number];
  buttons: { id: string; label: string; primary?: boolean; danger?: boolean }[];
}

/** Shows a dialog. Resolves to `null` if it's dismissed. */
export function ask(question: Question): Promise<{ button: string; value: string } | null> {
  return new Promise((resolve) => {
    const dialog = h("dialog");
    const field = h("input", { value: question.input ?? "", type: "text", spellcheck: false });
    const finish = (button: string | null) => {
      dialog.remove();
      resolve(button === null ? null : { button, value: field.value });
    };
    const body = (question.body ?? []).map((part) => (typeof part === "string" ? h("p", {}, part) : part));
    const buttons = question.buttons.map((b) => {
      const kind = b.primary ? "button.primary" : b.danger ? "button.danger" : "button";
      return h(kind as "button", { type: "button", onclick: () => finish(b.id) }, b.label);
    });
    dialog.append(h("h2", {}, question.title), h("div.body", {}, ...body));
    if (question.input !== undefined) dialog.append(field);
    dialog.append(h("div.buttons", {}, ...buttons));
    dialog.oncancel = () => finish(null);
    field.onkeydown = (e) => {
      const primary = question.buttons.find((b) => b.primary);
      if (e.key === "Enter" && !e.isComposing && primary) finish(primary.id);
    };
    document.body.append(dialog);
    dialog.showModal();
    if (question.input !== undefined) {
      field.focus();
      field.setSelectionRange(...(question.select ?? [0, field.value.length]));
    }
  });
}

export interface NoticeOptions {
  bad?: boolean;
  /** Green, with a check mark. */
  good?: boolean;
  /** Smaller text below. */
  detail?: string;
  action?: { label: string; run(): void };
}

export function notice(text: string, { bad, good, detail, action }: NoticeOptions = {}): void {
  let stack = document.querySelector(".notices");
  if (!stack) document.body.append((stack = h("div.notices", { role: "status" })));
  const el = h("div.notice", {}, detail ? h("div", {}, text, h("div.detail", {}, detail)) : text);
  if (bad) el.classList.add("bad");
  if (good) {
    el.classList.add("good");
    el.prepend(h("span", { "aria-hidden": "true" }, "✓"));
  }
  if (action) {
    el.append(h("button", { onclick: () => (el.remove(), action.run()) }, action.label));
  }
  el.append(h("button.close", { "aria-label": "Dismiss", onclick: () => el.remove() }, "×"));
  stack.append(el);
  setTimeout(() => el.remove(), bad || action ? 12000 : 5000);
}

export interface MenuItem {
  label: string;
  run(): unknown;
  /** Draws a line above it. */
  apart?: boolean;
}

export function contextMenu(e: MouseEvent, items: MenuItem[], failed: (e: unknown) => void): void {
  e.preventDefault();
  const close = () => {
    menu.remove();
    document.removeEventListener("pointerdown", outside, true);
    document.removeEventListener("keydown", escape, true);
  };
  const outside = (e: Event) => menu.contains(e.target as Node) || close();
  const escape = (e: KeyboardEvent) => e.key === "Escape" && close();
  const menu = h("div.menu", { role: "menu" }, ...items.flatMap((item) => [...(item.apart ? [h("hr")] : []), h("button", {
    role: "menuitem",
    onclick: async () => {
      close();
      try {
        await item.run();
      } catch (e) {
        failed(e);
      }
    },
  }, item.label)]));
  document.body.append(menu);
  menu.style.left = `${Math.min(e.clientX, innerWidth - menu.offsetWidth - 8)}px`;
  menu.style.top = `${Math.min(e.clientY, innerHeight - menu.offsetHeight - 8)}px`;
  document.addEventListener("pointerdown", outside, true);
  document.addEventListener("keydown", escape, true);
}
