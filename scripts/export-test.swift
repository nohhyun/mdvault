// Describes a PDF for export-test.py: export-test.swift <pdf>, as JSON.
import AppKit
import PDFKit

let pdf = PDFDocument(url: URL(fileURLWithPath: CommandLine.arguments[1]))!
var pages: [[String: Any]] = []
var fonts: [String: [String]] = [:]
for n in 0..<pdf.pageCount {
  let page = pdf.page(at: n)!, size = page.bounds(for: .mediaBox)
  let lines = page.selection(for: size)?.selectionsByLine() ?? []
  let boxes = lines.filter { !($0.string ?? "").trimmingCharacters(in: .whitespaces).isEmpty }.map { $0.bounds(for: page) }
  // Only what can be seen: WebKit also writes the start of the next page, but cut off.
  let area = NSRect(x: 0, y: 75, width: size.width, height: size.height - 75 - 71)
  let visible = (page.selection(for: area)?.selectionsByLine() ?? []).filter { !($0.string ?? "").trimmingCharacters(in: .whitespaces).isEmpty }
  let last = visible.min { $0.bounds(for: page).midY < $1.bounds(for: page).midY }
  pages.append([
    "last": last?.string ?? "",
    "text": page.string ?? "", "left": boxes.map(\.minX).min() ?? 0, "right": size.width - (boxes.map(\.maxX).max() ?? 0),
    "bottom": boxes.map(\.minY).min() ?? 0,
  ])
}
for what in CommandLine.arguments.dropFirst(2) {
  var found = Set<String>()
  for match in pdf.findString(what, withOptions: []) {
    let text = match.attributedString!
    text.enumerateAttribute(.font, in: NSRange(location: 0, length: text.length)) { font, _, _ in
      if let font = font as? NSFont { found.insert("\(font.fontName) \(font.isFixedPitch)") }
    }
  }
  fonts[what] = found.sorted()
}
print(String(data: try! JSONSerialization.data(withJSONObject: ["pages": pages, "fonts": fonts]), encoding: .utf8)!)
