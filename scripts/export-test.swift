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
  pages.append([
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
