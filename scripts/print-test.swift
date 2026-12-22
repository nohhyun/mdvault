// Measures a printed note: print-test.swift <pdf> <note>. Used by print-test.sh.
import AppKit
import PDFKit

let arguments = CommandLine.arguments
guard let pdf = PDFDocument(url: URL(fileURLWithPath: arguments[1])), pdf.pageCount > 0 else {
  print("FAILED there is no PDF"); exit(1)
}
let note = try! String(contentsOfFile: arguments[2], encoding: .utf8)
// As in src-tauri/src/print.rs, and the padding in style.css.
let top = 72.0, bottom = 76.0, sides = 83.0, padding = 3.0
let paper = pdf.page(at: 0)!.bounds(for: .mediaBox)
var failed = false

func expect(_ what: String, _ problems: [String]) {
  print(problems.isEmpty ? "ok" : "FAILED", what)
  for p in problems.prefix(5) { print("    \(p)") }
  failed = failed || !problems.isEmpty
}

struct Line { var text: String; var box: NSRect; var characters: [(Character, NSRect)] }

/// The lines of the note on a page, from top to bottom, without the page's header and footer.
func lines(_ page: PDFPage) -> [Line] {
  let area = NSRect(x: 0, y: bottom - 4, width: paper.width, height: paper.height - top - bottom + 8)
  guard let all = page.selection(for: area) else { return [] }
  return all.selectionsByLine().compactMap { part in
    guard let text = part.string?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return nil }
    var characters: [(Character, NSRect)] = []
    for r in 0..<part.numberOfTextRanges(on: page) {
      let range = part.range(at: r, on: page)
      let string = (page.string! as NSString).substring(with: range)
      var at = range.location
      for c in string {
        // Not `characterBounds(at:)`, which counts without line ends.
        let one = page.selection(for: NSRange(location: at, length: String(c).utf16.count))
        characters.append((c, one?.bounds(for: page) ?? .zero))
        at += String(c).utf16.count
      }
    }
    return Line(text: text, box: part.bounds(for: page), characters: characters)
  }.sorted { $0.box.midY > $1.box.midY }
}
let pages = (0..<pdf.pageCount).map { lines(pdf.page(at: $0)!) }

// ---- Ink: what is really on the paper, including anything cut off.
let scale = 4.0
func ink(_ page: PDFPage) -> (left: Double, right: Double, top: Double, bottom: Double)? {
  let w = Int(paper.width * scale), h = Int(paper.height * scale)
  let map = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: w, pixelsHigh: h, bitsPerSample: 8, samplesPerPixel: 4,
    hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: w * 4, bitsPerPixel: 32)!
  let c = NSGraphicsContext(bitmapImageRep: map)!.cgContext
  c.setFillColor(.white)
  c.fill(CGRect(x: 0, y: 0, width: w, height: h))
  c.scaleBy(x: scale, y: scale)
  page.draw(with: .mediaBox, to: c)
  let data = map.bitmapData!
  // Skips the header and footer, which macOS puts nearer the edges.
  let from = Int(50 * scale), to = Int((paper.height - 50) * scale)
  var box = (w, -1, h, -1)
  for y in from..<to {
    for x in 0..<w where data[y * w * 4 + x * 4] < 225 {
      box = (min(box.0, x), max(box.1, x), min(box.2, y), max(box.3, y))
    }
  }
  return box.1 < 0 ? nil : (Double(box.0) / scale, Double(box.1 + 1) / scale, Double(box.2) / scale, Double(box.3 + 1) / scale)
}
var margins: [String] = [], cut: [String] = []
for n in 0..<pdf.pageCount {
  guard let i = ink(pdf.page(at: n)!) else { margins.append("page \(n + 1) is empty"); continue }
  let right = paper.width - i.right, low = paper.height - i.bottom
  let where_ = String(format: "page %d: left %.1f, right %.1f, top %.1f, bottom %.1f", n + 1, i.left, right, i.top, low)
  if i.left < sides - 0.5 || right < sides - 0.5 || i.top < top - 0.5 || low < bottom - 0.5 { margins.append(where_) }
  // The last page may hold just a few words.
  if n < pdf.pageCount - 1, i.left > sides + padding + 6 || right > sides + padding + 6 { margins.append("too narrow, " + where_) }
  // The web view cuts at exactly this line. Ink that reaches it has probably lost something.
  if i.left < sides + 0.5 || right < sides + 0.5 { cut.append(where_) }
}
expect("everything is inside the margins, and fills the width", margins)
expect("nothing is cut off at the sides", cut)

// ---- Completeness
func plain(_ s: String) -> String {
  String(s.unicodeScalars.filter { CharacterSet.alphanumerics.contains($0) }).precomposedStringWithCanonicalMapping.lowercased()
}
/// Table headings repeat on each page, and columns may be read in another order, so words are looked up one by one.
let printed = pages.flatMap { $0 }.map { $0.text }.joined(separator: "\n")
let joined = plain(printed)
let wanted = note.split { $0.isWhitespace || $0 == "|" }.map { plain(String($0)) }.filter { !$0.isEmpty && $0 != "js" }
expect("no words are missing", Array(Set(wanted.filter { !joined.contains($0) })).sorted())
expect("the end of the note is there", joined.hasSuffix(plain("The very last words.")) ? [] : [String(printed.suffix(80))])

// ---- Page breaks
var stranded: [String] = [], headings = 0
for (n, page) in pages.enumerated() {
  for (i, line) in page.enumerated() where line.text.hasPrefix("Heading ") {
    headings += 1
    let below = page[(i + 1)...].filter { !$0.text.hasPrefix("Heading ") && $0.box.midY < line.box.minY }
    if below.isEmpty { stranded.append("page \(n + 1): \(line.text)") }
  }
}
let expected = note.components(separatedBy: "# Heading ").count - 1
expect("\(expected) headings are there, none alone at the bottom of a page",
  stranded + (headings == expected ? [] : ["found \(headings)"]))
var short: [String] = []
for (n, page) in pages.dropLast().enumerated() {
  if let last = page.last, last.box.minY > paper.height * 0.45 { short.append(String(format: "page %d ends %.0f points up", n + 1, last.box.minY)) }
}
expect("no page is left half empty", short)

// ---- Line breaks, in the running text only: full lines, which end at the right edge.
var uneven: [String] = [], loose: [String] = [], full = 0, hyphens = 0
let edge = paper.width - sides - padding
var gaps: [Double] = []
for (n, page) in pages.enumerated() {
  for (i, line) in page.enumerated() where line.box.minX < sides + padding + 2 && line.text.count > 55 {
    if line.text.hasPrefix("row") || line.text.contains("wide wide") || line.text.contains("/without") { continue }
    let next = i + 1 < page.count ? page[i + 1] : nil
    let letters = line.characters.filter { !$0.0.isWhitespace && $0.1.width > 0 }
    guard let last = letters.last else { continue }
    let paragraphGoesOn = next.map { $0.box.minX < sides + padding + 2 && line.box.midY - $0.box.midY < 20 && !line.text.hasSuffix(".") } ?? false
    if !paragraphGoesOn { continue }
    full += 1
    if "-‐\u{ad}".contains(last.0) { hyphens += 1 }
    if abs(last.1.maxX - edge) > 2.5 { uneven.append(String(format: "page %d, %.1f points off: …%@", n + 1, last.1.maxX - edge, String(line.text.suffix(20)))) }
    let words = line.text.split(separator: " ").count
    let used = letters.reduce(0.0) { $0 + $1.1.width }
    let gap = (last.1.maxX - letters[0].1.minX - used) / Double(max(1, words - 1))
    gaps.append(gap)
    if gap > 7 { loose.append(String(format: "page %d, gaps of %.1f points: %@…", n + 1, gap, String(line.text.prefix(30)))) }
  }
}
gaps.sort()
expect("\(full) full lines all end at the right edge", uneven + (full > 100 ? [] : ["only \(full) lines measured"]))
expect("the gaps between words are even" + (gaps.isEmpty ? "" : String(format: " (typically %.1f points, at most %.1f)", gaps[gaps.count / 2], gaps.last!)),
  Double(loose.count) > Double(full) * 0.03 ? loose : [])
expect("words are hyphenated (\(hyphens) times)", hyphens > 3 ? [] : ["only \(hyphens)"])

// ---- Page numbers
let numbers = (0..<pdf.pageCount).filter { !(pdf.page(at: $0)!.string ?? "").contains("Page \($0 + 1) of \(pdf.pageCount)") }
expect("all \(pdf.pageCount) pages are numbered", numbers.map { "page \($0 + 1)" })
exit(failed ? 1 : 0)
