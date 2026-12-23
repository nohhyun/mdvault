import { type Block, COLORS, displayed, type Inline, type Style } from "./model";
import type { Picture } from "./pictures";

export interface Part {
  name: string;
  text?: string;
  /** Base64. */
  data?: string;
}

const SPACES = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" '
  + 'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
  + 'xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"';
const RELATIONS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const HEADER = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n';

/** In twentieths of a point: a letter page with sides of 1.2 inches. */
const PAGE = { width: 12240, height: 15840, top: 1440, sides: 1728 };
const LINE = PAGE.width - 2 * PAGE.sides;
/** Everyone has these: a Word file only names its fonts. */
const TEXT_FONT = "Georgia";
const CODE_FONT = "Courier New";

export const escape = (s: string) => s.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
const size = (points: number) => `<w:sz w:val="${points * 2}"/><w:szCs w:val="${points * 2}"/>`;
const font = (name: string) => `<w:rFonts w:ascii="${name}" w:hAnsi="${name}" w:cs="${name}"/>`;

/** The parts of a .docx, which is a zip of XML files. */
export function toWord(blocks: Block[], title: string): Part[] {
  const writer = new Writer();
  // A single first heading at the top is the title, and the others move up one level.
  const titled = blocks[0]?.type === "heading" && blocks[0].level === 1
    && blocks.every((b, i) => i === 0 || b.type !== "heading" || b.level > 1);
  writer.shift = titled ? 1 : 0;
  const body = (titled ? writer.paragraph(writer.inline((blocks[0] as Block & { type: "heading" }).content), "Title") : "")
    + writer.blocks(titled ? blocks.slice(1) : blocks);
  const page = `<w:sectPr><w:footerReference w:type="default" r:id="footer"/><w:pgSz w:w="${PAGE.width}" w:h="${PAGE.height}"/>`
    + `<w:pgMar w:top="${PAGE.top}" w:right="${PAGE.sides}" w:bottom="${PAGE.top}" w:left="${PAGE.sides}" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>`;
  const xml = (name: string, text: string): Part => ({ name, text: HEADER + text });
  const pictures = [...writer.pictures.values()];
  return [
    xml("[Content_Types].xml", contentTypes()),
    xml("_rels/.rels", relations([
      ["document", "officeDocument", "word/document.xml"],
    ]).replace("</Relationships>", '<Relationship Id="core" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>')),
    xml("docProps/core.xml", '<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" '
      + `xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>${escape(title)}</dc:title></cp:coreProperties>`),
    xml("word/document.xml", `<w:document ${SPACES}><w:body>${body}${page}</w:body></w:document>`),
    xml("word/styles.xml", styles()),
    xml("word/settings.xml", `<w:settings ${SPACES}><w:footnotePr><w:footnote w:id="-1"/><w:footnote w:id="0"/></w:footnotePr>`
      + '<w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat></w:settings>'),
    xml("word/numbering.xml", numbering(writer.lists)),
    xml("word/footnotes.xml", `<w:footnotes ${SPACES}><w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>`
      + '<w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>'
      + `${writer.footnotes.join("")}</w:footnotes>`),
    xml("word/_rels/footnotes.xml.rels", relations(writer.relations("footnotes"))),
    xml("word/footer.xml", `<w:ftr ${SPACES}>${writer.paragraph('<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>PAGE</w:instrText></w:r>'
      + '<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>', "Footer")}</w:ftr>`),
    xml("word/_rels/document.xml.rels", relations([
      ["styles", "styles", "styles.xml"], ["settings", "settings", "settings.xml"], ["numbering", "numbering", "numbering.xml"],
      ["footnotes", "footnotes", "footnotes.xml"], ["footer", "footer", "footer.xml"], ...writer.relations("document"),
    ])),
    ...pictures.map((p) => ({ name: `word/media/${p.name}`, data: p.data })),
  ];
}

type Relation = [id: string, type: string, target: string, external?: boolean];

const relations = (list: Relation[]) => '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
  + list.map(([id, type, target, external]) =>
    `<Relationship Id="${id}" Type="${RELATIONS}${type}" Target="${escape(target)}"${external ? ' TargetMode="External"' : ""}/>`).join("")
  + "</Relationships>";

class Writer {
  shift = 0;
  pictures = new Map<string, Picture>();
  footnotes: string[] = [];
  /** For each list: whether it's numbered, and where it starts. A list of its own starts again. */
  lists: { ordered: boolean; start: number; level: number }[] = [];
  /** Each file lists what it refers to by itself. */
  #file: "document" | "footnotes" = "document";
  #relations: Record<"document" | "footnotes", Map<string, Relation>> = { document: new Map(), footnotes: new Map() };
  #drawings = 0;

  relations = (file: "document" | "footnotes") => [...this.#relations[file].values()];

  #relate(type: string, target: string, external = false): string {
    const known = this.#relations[this.#file];
    let relation = known.get(target);
    if (!relation) known.set(target, (relation = [`r${known.size + 1}`, type, target, external]));
    return relation[0];
  }

  paragraph(runs: string, style = "", properties = ""): string {
    return `<w:p><w:pPr>${style && `<w:pStyle w:val="${style}"/>`}${properties}</w:pPr>${runs}</w:p>`;
  }

  /** `indent` is in twentieths of a point, `level` that of the list around it. */
  blocks(blocks: Block[], { style = "", indent = 0, level = -1 } = {}): string {
    const indented = indent ? `<w:ind w:left="${indent}"/>` : "";
    return blocks.map((block): string => {
      switch (block.type) {
        case "heading":
          return this.paragraph(this.inline(block.content), `Heading${Math.max(1, block.level - this.shift)}`, indented);
        case "paragraph": {
          const text = this.inline(block.content);
          return this.paragraph(displayed(block.content) ? `<m:oMathPara>${text}</m:oMathPara>` : text, style, indented);
        }
        case "quote":
          return this.blocks(block.blocks, { style: "Quote", indent: indent + 500, level });
        case "code":
          return this.paragraph(block.lines.map((line) => line.map((part) =>
            run(part.text, part.color ? `<w:color w:val="${COLORS[part.color].light}"/>` : "")).join("")).join("<w:r><w:br/></w:r>"), "Code", indented);
        case "rule":
          return this.paragraph("", "", '<w:pBdr><w:bottom w:val="single" w:sz="4" w:space="1" w:color="999999"/></w:pBdr>');
        case "table":
          return this.#table(block, indent);
        case "list":
          return this.#list(block, style, level + 1);
      }
    }).join("");
  }

  #list(list: Block & { type: "list" }, style: string, level: number): string {
    level = Math.min(level, 8);
    this.lists.push({ ordered: list.ordered, start: list.start, level });
    const id = this.lists.length;
    const indent = 360 * (level + 1) + 60;
    return list.items.map((item) => {
      // The first paragraph carries the number, bullet or box. What follows lines up with it.
      const [first, ...rest] = item.blocks[0]?.type === "paragraph" ? item.blocks : [{ type: "paragraph", content: [] } as Block, ...item.blocks];
      const text = this.inline((first as Block & { type: "paragraph" }).content);
      const box = item.checked === undefined ? "" : run(`${item.checked ? "☒" : "☐"} `, '<w:rFonts w:ascii="Segoe UI Symbol" w:hAnsi="Segoe UI Symbol" w:eastAsia="Segoe UI Symbol"/>');
      const place = box ? `<w:ind w:left="${indent}" w:hanging="300"/>` : `<w:numPr><w:ilvl w:val="${level}"/><w:numId w:val="${id}"/></w:numPr>`;
      return this.paragraph(box + text, style || "ListParagraph", place) + this.blocks(rest, { style: style || "ListParagraph", indent, level });
    }).join("");
  }

  #table({ columns, head, rows }: Block & { type: "table" }, indent: number): string {
    const total = LINE - indent;
    const widths = columns.map((c) => Math.round(c.width * total));
    const line = (cells: Inline[][], first: boolean) =>
      `<w:tr><w:trPr><w:cantSplit/>${first ? "<w:tblHeader/>" : ""}</w:trPr>${cells.map((cell, i) =>
        `<w:tc><w:tcPr><w:tcW w:w="${widths[i]}" w:type="dxa"/></w:tcPr>${
          this.paragraph(this.inline(cell, first ? { bold: true } : {}, widths[i]), "TableText", `<w:jc w:val="${columns[i]!.align}"/>`)}</w:tc>`).join("")}</w:tr>`;
    const thick = (side: string) => `<w:${side} w:val="single" w:sz="10" w:space="0" w:color="111111"/>`;
    return `<w:tbl><w:tblPr><w:tblW w:w="${total}" w:type="dxa"/>${indent ? `<w:tblInd w:w="${indent}" w:type="dxa"/>` : ""}`
      + `<w:tblBorders>${thick("top")}${thick("bottom")}<w:insideH w:val="single" w:sz="4" w:space="0" w:color="D9D9D9"/></w:tblBorders>`
      + '<w:tblLayout w:type="fixed"/><w:tblCellMar><w:left w:w="90" w:type="dxa"/><w:right w:w="90" w:type="dxa"/></w:tblCellMar></w:tblPr>'
      + `<w:tblGrid>${widths.map((w) => `<w:gridCol w:w="${w}"/>`).join("")}</w:tblGrid>`
      + `${line(head, true)}${rows.map((row) => line(row, false)).join("")}</w:tbl>${this.paragraph("", "TableText")}`;
  }

  inline(content: Inline[], more: Style = {}, room = LINE): string {
    return content.map((part): string => {
      switch (part.type) {
        case "text": return run(part.text, properties({ ...part, ...more }));
        case "break": return "<w:r><w:br/></w:r>";
        case "link":
          return `<w:hyperlink r:id="${this.#relate("hyperlink", part.href, true)}">${this.inline(part.content, more, room)
            .replaceAll("<w:r><w:rPr>", '<w:r><w:rPr><w:rStyle w:val="Hyperlink"/>')}</w:hyperlink>`;
        case "picture": return this.#picture(part.picture, part.alt, room);
        case "formula": return `<m:oMath>${part.code}</m:oMath>`;
        case "footnote": return this.#footnote(part.blocks);
      }
    }).join("");
  }

  #footnote(blocks: Block[]): string {
    // Word doesn't allow a footnote inside another.
    if (this.#file === "footnotes") return "";
    this.#file = "footnotes";
    const id = this.footnotes.length + 1;
    const mark = '<w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr>';
    const text = this.blocks(blocks.length > 0 ? blocks : [{ type: "paragraph", content: [] }], { style: "FootnoteText" });
    this.footnotes.push(`<w:footnote w:id="${id}">${text.replace("</w:pPr>", `</w:pPr>${mark}<w:footnoteRef/></w:r>${run(" ")}`)}</w:footnote>`);
    this.#file = "document";
    return `${mark}<w:footnoteReference w:id="${id}"/></w:r>`;
  }

  #picture(picture: Picture, alt: string, room: number): string {
    this.pictures.set(picture.name, picture);
    // 635 of Word's units to a twentieth of a point, 9525 to a pixel. At most 6.5 inches high.
    const scale = Math.min(1, ((room - 180) * 635) / (picture.width * 9525), (6.5 * 914400) / (picture.height * 9525));
    const extent = `cx="${Math.round(picture.width * 9525 * scale)}" cy="${Math.round(picture.height * 9525 * scale)}"`;
    const id = ++this.#drawings;
    const main = "http://schemas.openxmlformats.org/drawingml/2006";
    return `<w:r><w:drawing><wp:inline xmlns:wp="${main}/wordprocessingDrawing" distT="0" distB="0" distL="0" distR="0"><wp:extent ${extent}/>`
      + `<wp:docPr id="${id}" name="Picture ${id}" descr="${escape(alt)}"/><a:graphic xmlns:a="${main}/main"><a:graphicData uri="${main}/picture">`
      + `<pic:pic xmlns:pic="${main}/picture"><pic:nvPicPr><pic:cNvPr id="${id}" name="${picture.name}"/><pic:cNvPicPr/></pic:nvPicPr>`
      + `<pic:blipFill><a:blip r:embed="${this.#relate("image", `media/${picture.name}`)}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>`
      + `<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext ${extent}/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>`
      + "</a:graphicData></a:graphic></wp:inline></w:drawing></w:r>";
  }
}

const run = (text: string, properties = "") => `<w:r><w:rPr>${properties}</w:rPr><w:t xml:space="preserve">${escape(text)}</w:t></w:r>`;

/** Word insists on this order. */
const properties = (s: Style) => (s.code ? font(CODE_FONT) : "") + (s.bold ? "<w:b/>" : "") + (s.italic ? "<w:i/>" : "")
  + (s.strike ? "<w:strike/>" : "") + (s.code ? "<w:noProof/>" : "")
  + (s.raised ? '<w:vertAlign w:val="superscript"/>' : s.lowered ? '<w:vertAlign w:val="subscript"/>' : "");

const contentTypes = () => {
  const main = "application/vnd.openxmlformats-officedocument.wordprocessingml";
  return '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
    + '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>'
    + '<Default Extension="png" ContentType="image/png"/><Default Extension="jpg" ContentType="image/jpeg"/>'
    + '<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>'
    + [["document", "document.main"], ["styles", "styles"], ["settings", "settings"], ["numbering", "numbering"], ["footnotes", "footnotes"], ["footer", "footer"]]
      .map(([name, type]) => `<Override PartName="/word/${name}.xml" ContentType="${main}.${type}+xml"/>`).join("")
    + "</Types>";
};

/** Each list has a definition of its own, so that its numbers start where they should in every program. */
function numbering(lists: Writer["lists"]): string {
  const levels = (format: (i: number) => [string, string], start: number, level: number) => Array.from({ length: 9 }, (_, i) => {
    const [kind, text] = format(i);
    return `<w:lvl w:ilvl="${i}"><w:start w:val="${i === level ? start : 1}"/><w:numFmt w:val="${kind}"/><w:lvlText w:val="${text}"/><w:lvlJc w:val="left"/>`
      + `<w:pPr><w:ind w:left="${360 * (i + 1) + 60}" w:hanging="300"/></w:pPr></w:lvl>`;
  }).join("");
  const abstract = (id: number, inside: string) => `<w:abstractNum w:abstractNumId="${id}"><w:multiLevelType w:val="hybridMultilevel"/>${inside}</w:abstractNum>`;
  return `<w:numbering ${SPACES}>`
    + lists.map(({ ordered, start, level }, n) => abstract(n + 1, levels((i) =>
      ordered ? [["decimal", "lowerLetter", "lowerRoman"][i % 3]!, `%${i + 1}.`] : ["bullet", "•◦▪"[i % 3]!], start, level))).join("")
    + lists.map((_, n) => `<w:num w:numId="${n + 1}"><w:abstractNumId w:val="${n + 1}"/></w:num>`).join("")
    + "</w:numbering>";
}

function styles(): string {
  const style = (id: string, name: string, paragraph: string, text: string, next = "") =>
    `<w:style w:type="paragraph" w:styleId="${id}"><w:name w:val="${name}"/><w:basedOn w:val="Normal"/>${next && `<w:next w:val="${next}"/>`}`
    + `<w:qFormat/><w:pPr>${paragraph}</w:pPr><w:rPr>${text}</w:rPr></w:style>`;
  const spacing = (before: number, after: number, line = 240) => `<w:spacing w:before="${before}" w:after="${after}" w:line="${line}" w:lineRule="auto"/>`;
  const heading = (level: number, points: number, before: number) => style(`Heading${level}`, `heading ${level}`,
    `<w:keepNext/><w:keepLines/>${spacing(before, 100)}<w:outlineLvl w:val="${level - 1}"/>`, `<w:b/>${size(points)}`, "Normal");
  return `<w:styles ${SPACES}><w:docDefaults><w:rPrDefault><w:rPr>${font(TEXT_FONT)}${size(10.5)}<w:lang w:val="en-US" w:eastAsia="ko-KR"/></w:rPr></w:rPrDefault>`
    + `<w:pPrDefault><w:pPr>${spacing(0, 140, 300)}</w:pPr></w:pPrDefault></w:docDefaults>`
    + '<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>'
    + style("Title", "Title", `<w:keepNext/>${spacing(0, 240)}`, `<w:b/>${size(23)}`, "Normal")
    + [[1, 14.5, 360], [2, 12, 280], [3, 11, 240], [4, 10.5, 200], [5, 10.5, 200], [6, 10.5, 200]].map(([l, p, b]) => heading(l!, p!, b!)).join("")
    + style("Quote", "Quote", spacing(160, 200, 300), '<w:i/><w:color w:val="404040"/>')
    + style("ListParagraph", "List Paragraph", spacing(0, 50, 300), "")
    + style("TableText", "Table Text", spacing(50, 50), size(9.5))
    + style("Code", "Code", `<w:shd w:val="clear" w:color="auto" w:fill="F5F5F3"/>${spacing(160, 200, 260)}`, `${font(CODE_FONT)}<w:noProof/>${size(9)}`)
    + style("FootnoteText", "footnote text", spacing(0, 0), size(8.5))
    + style("Footer", "footer", '<w:jc w:val="center"/>', size(9))
    + '<w:style w:type="character" w:styleId="FootnoteReference"><w:name w:val="footnote reference"/><w:rPr><w:vertAlign w:val="superscript"/></w:rPr></w:style>'
    + '<w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="1F4F63"/><w:u w:val="single"/></w:rPr></w:style></w:styles>';
}
