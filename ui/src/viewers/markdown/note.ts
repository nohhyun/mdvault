import type { Api } from "../../api";
import type { Doc } from "../../documents";
import { h } from "../../dom";
import { diagrams } from "./diagrams";
import { highlight } from "./highlight";
import { typeset } from "./math";

/** The formatted note as it is now, saved or not, ready to leave the app: code is colored,
 *  formulas are typeset, diagrams are drawn in light colors, and links to other notes are plain
 *  text. */
export async function finishedNote(api: Api, doc: Doc): Promise<HTMLElement> {
  const note = h("article");
  // Never attached to the page, so images don't load until something asks for them.
  note.innerHTML = await api.render(doc.path, doc.text);
  for (const link of note.querySelectorAll<HTMLElement>("a.internal, a.removed, a.unresolved")) {
    const heading = link.dataset.path === undefined && link.dataset.at ? findHeading(note, link.dataset.at) : null;
    if (heading?.id) link.replaceWith(h("a", { href: `#${heading.id}` }, ...link.childNodes));
    else link.replaceWith(...link.childNodes);
  }
  // Ids from notes carry a prefix.
  for (const link of note.querySelectorAll(".footnote-reference a")) {
    link.setAttribute("href", (link.getAttribute("href") ?? "").replace(/^#(?!md-)/, "#md-"));
  }
  await highlight(note, () => true, () => {});
  await typeset(note, () => true, (replace) => replace());
  await diagrams(note, () => true, (replace) => replace(), true);
  return note;
}

function findHeading(note: HTMLElement, at: string): Element | undefined {
  // The dollars of a formula are gone from the heading, but not from the link.
  const plain = (s: string) => s.replaceAll("$", "").trim().toLowerCase();
  return [...note.querySelectorAll("h1, h2, h3, h4, h5, h6")]
    .find((el) => el.id === `md-${at}` || el.id === `md-${plain(at)}` || plain(el.textContent ?? "") === plain(at));
}
