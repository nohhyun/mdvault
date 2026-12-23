import { h } from "../../../dom";

/** An image as it goes into an exported file. */
export interface Picture {
  name: string;
  mime: string;
  /** Base64. */
  data: string;
  /** Size on screen, in CSS pixels. */
  width: number;
  height: number;
}

export type Pictures = Map<HTMLImageElement, Picture>;

/** Enough for a full page at 300 dots per inch. */
const LARGEST = 2400;

/** Word and LaTeX can't hold a drawing, so each diagram becomes an image like any other. */
export function diagramsToImages(note: HTMLElement): void {
  for (const svg of note.querySelectorAll<SVGElement>(".diagram > svg")) {
    // It only has a size on a page.
    const [, , width, height] = svg.getAttribute("viewBox")!.split(" ");
    svg.setAttribute("width", width!);
    svg.setAttribute("height", height!);
    const src = URL.createObjectURL(new Blob([svg.outerHTML], { type: "image/svg+xml" }));
    svg.replaceWith(h("img", { src, alt: "Diagram" }));
  }
}

/**
 * Draws each image again, so that every format gets a PNG or JPEG the right way up, whatever the
 * original is. An image that can't be read is replaced by its description, and returned.
 */
export async function loadPictures(note: HTMLElement): Promise<{ pictures: Pictures; failed: string[] }> {
  const pictures: Pictures = new Map();
  const failed: string[] = [];
  const drawn = new Map<string, Picture>();
  for (const el of note.querySelectorAll("img")) {
    const src = el.getAttribute("src") ?? "";
    let picture = drawn.get(src);
    if (!picture) {
      try {
        picture = await draw(src, `image-${drawn.size + 1}`);
        drawn.set(src, picture);
      } catch {
        failed.push(decodeURIComponent(src.slice(src.lastIndexOf("/") + 1)));
        el.replaceWith(el.alt);
        continue;
      } finally {
        // Those of diagrams stay in memory otherwise.
        if (src.startsWith("blob:")) URL.revokeObjectURL(src);
      }
    }
    pictures.set(el, picture);
  }
  return { pictures, failed };
}

async function draw(src: string, name: string): Promise<Picture> {
  const image = new Image();
  // Without this, the canvas may not be read.
  image.crossOrigin = "anonymous";
  image.src = src;
  await image.decode();
  const width = image.naturalWidth || 600;
  const height = image.naturalHeight || 400;
  const longest = Math.max(width, height);
  // A drawing stays sharp at any size.
  const drawing = /\.svg$|^blob:/i.test(src);
  const scale = Math.min(drawing ? 4 : 1, LARGEST / longest);
  const photo = /\.(jpe?g|hei[cf]|avif)$/i.test(src);
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(width * scale));
  canvas.height = Math.max(1, Math.round(height * scale));
  const c = canvas.getContext("2d")!;
  if (photo) {
    // A JPEG can't be see-through, and would turn black there.
    c.fillStyle = "white";
    c.fillRect(0, 0, canvas.width, canvas.height);
  }
  c.drawImage(image, 0, 0, canvas.width, canvas.height);
  const mime = photo ? "image/jpeg" : "image/png";
  return { name: `${name}.${photo ? "jpg" : "png"}`, mime, data: read(canvas, mime), width, height };
}

/** LaTeX can't use the Mac's emoji font, so an emoji becomes a small picture. */
export function drawEmoji(emoji: string): Picture {
  const size = 160;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const c = canvas.getContext("2d")!;
  c.font = `${size * 0.8}px "Apple Color Emoji", sans-serif`;
  c.textAlign = "center";
  c.textBaseline = "middle";
  c.fillText(emoji, size / 2, size * 0.54);
  return { name: emojiName(emoji), mime: "image/png", data: read(canvas, "image/png"), width: 16, height: 16 };
}

export const emojiName = (emoji: string) =>
  `emoji-${[...emoji].map((c) => c.codePointAt(0)!.toString(16)).join("-")}.png`;

function read(canvas: HTMLCanvasElement, mime: string): string {
  const data = canvas.toDataURL(mime, 0.88);
  return data.slice(data.indexOf(",") + 1);
}
