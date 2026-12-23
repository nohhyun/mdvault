"""Checks the files that export-test.sh made: export-test.py <work folder>

The look of the Word file in Word or Google Docs has to be checked by eye."""
import base64, glob, html, json, os, re, struct, subprocess, sys, unicodedata, zipfile
import xml.etree.ElementTree as xml

work = sys.argv[1]
note = open(f"{work}/vault/export.md").read()
failed = False
file = {name: f"{work}/out/{name}-export.{ending}" for name, ending in
        dict(html="html", word="docx", pdf="pdf", latex="tex", latexpdf="pdf").items()}

def expect(what, problems):
    global failed
    print("FAILED" if problems else "ok", what, *(f"\n    {str(p)[:200]}" for p in list(problems)[:6]))
    failed |= bool(problems)

plain = lambda s: "".join(c for c in unicodedata.normalize("NFKC", s) if c.isalnum()).lower()
# Formulas are checked by themselves.
formulas = note[note.index("## Formulas"):note.index("## The table")]
note = note.replace(formulas, "")
# What a reader sees: without addresses, languages, and names of images.
seen = re.sub(r"```mermaid\nflowchart.*?```", " ", note, flags=re.S)  # Drawn, so not text in every format.
seen = re.sub(r"```\w+|\]\([^)]*\)|!\[[^\]]*|\[\^k\]:?", " ", seen)
wanted = sorted({plain(w) for w in re.split(r"[\s|/`]+", seen)} - {""})
def missing(text):
    text = plain(text)
    return [w for w in wanted if w not in text]

W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
png = lambda data: struct.unpack(">II", data[16:24]) if data[:4] == b"\x89PNG" else (1, 1) if data[:3] == b"\xff\xd8\xff" else None

# ---- Web page
page = open(file["html"]).read()
expect("web page: no words are missing", missing(html.unescape(re.sub(r"<[^>]+>", " ", re.sub(r"</?(em|strong|del|span|code)[^>]*>", "", page.split("<body>")[1])))))
images = [base64.b64decode(d) for d in re.findall(r'src="data:image/\w+;base64,([^"]+)', page)]
expect("web page: images are inside", [] if len(images) == 4 and all(png(i) for i in images) else [len(images)])
drawings = re.findall(r'<div class="diagram"><svg.*?</svg>', page, re.S)
expect("web page: diagrams are drawn", [] if len(drawings) == 2 and "여행" in drawings[0] else [len(drawings)])
expect("web page: diagrams are only shapes and text", re.findall(r"<(?:a|image|style|script|foreignObject|animate)\b|\son\w+=|href", "".join(drawings)))
expect("web page: needs nothing else", re.findall(r'(?:src|srcset)="(?!data:)[^"]*|<script|<link|url\((?!data:)[^)]*|vault:|data-path[^>]*', page))
expect("web page: formulas are typeset, with their fonts", [] if (page.count('class="katex"'), page.count("url(data:font/woff2")) == (15, 20) else
       [(page.count('class="katex"'), page.count("url(data:font/woff2"))])
expect("web page: a mistake stays as written, amounts aren't formulas", [t for t in [r"$\nope{1}$", "It costs $5-$10 or US$5 and US$6."] if t not in page])

# ---- Word
z = zipfile.ZipFile(file["word"])
bad = []
for name in z.namelist():
    if name.endswith((".xml", ".rels")):
        try: xml.fromstring(z.read(name))
        except xml.ParseError as e: bad.append((name, e))
expect("Word: the package is sound", bad + ([z.testzip()] if z.testzip() else []))
document = xml.fromstring(z.read("word/document.xml"))
words = lambda root: "\n".join("".join(t.text or "" if t.tag == W + "t" else " " for t in p.iter() if t.tag in (W + "t", W + "br")) for p in root.iter(W + "p"))
expect("Word: no words are missing", missing(words(document) + words(xml.fromstring(z.read("word/footnotes.xml")))))
refused = [r"$\nope{1}$", r"$\cancel{x}$", "$5-$10"]
expect("Word: what can't be a formula is kept as written", [t for t in refused if t not in words(document)])
# What each part of a formula holds, in the order that Word insists on. "+" is anything that can stand by itself.
M = "{http://schemas.openxmlformats.org/officeDocument/2006/math}"
holds = {"oMathPara": "oMath", "oMath": "+", "e": "+", "num": "+", "den": "+", "sub": "+", "sup": "+", "deg": "+", "lim": "+", "f": "fPr? num den",
    "rad": "radPr? deg e", "sSup": "e sup", "sSub": "e sub", "sSubSup": "e sub sup", "nary": "naryPr sub sup e", "naryPr": "chr limLoc subHide? supHide?",
    "d": "dPr e", "dPr": "begChr endChr", "m": "mPr mr+", "mPr": "plcHide mcs", "mcs": "mc+", "mc": "mcPr", "mcPr": "count mcJc", "mr": "e+", "eqArr": "e+",
    "acc": "accPr e", "accPr": "chr", "bar": "barPr e", "barPr": "pos", "groupChr": "groupChrPr e", "groupChrPr": "chr pos vertJc", "borderBox": "e",
    "limLow": "e lim", "limUpp": "e lim", "fPr": "type", "radPr": "degHide", "r": "rPr? w:rPr t", "rPr": "nor? scr? sty?"}
alone = "f rad sSup sSub sSubSup nary d m eqArr acc bar groupChr borderBox limLow limUpp r".split()
def misplaced(el):
    names = "".join(c.tag.replace(M, "").replace(W, "w:") + " " for c in el)
    rule = holds.get(el.tag.replace(M, ""), "")
    pattern = f"(({'|'.join(alone)}) )*" if rule == "+" else "".join(re.sub(r"([\w:]+)", r"(\1 )", part) for part in rule.split())
    return [] if re.fullmatch(pattern, names) else [(el.tag.replace(M, ""), names)]
notes = xml.fromstring(z.read("word/footnotes.xml"))
parts = [el for root in (document, notes) for el in root.iter() if el.tag.startswith(M)]
expect("Word: formulas have the parts that Word expects", [p for el in parts for p in misplaced(el)])
count = lambda tag: sum(el.tag == M + tag for el in parts)
expect("Word: formulas are there", [] if (count("oMath"), count("oMathPara")) == (14, 6) else [(count("oMath"), count("oMathPara"))])
links = {r.get("Id"): r.get("Target") for r in xml.fromstring(z.read("word/_rels/document.xml.rels"))}
used = re.findall(rb'r:(?:id|embed)="([^"]+)', z.read("word/document.xml"))
expect("Word: everything it refers to exists", [u for u in used if u.decode() not in links]
       + [t for t in links.values() if not t.startswith("http") and f"word/{t}" not in z.namelist()])
sizes = [png(z.read(n)) for n in z.namelist() if n.startswith("word/media/")]
expect("Word: diagrams are sharp images", [] if len([s for s in sizes if s and max(s) > 1200]) >= 2 else sizes)
opened = subprocess.run(["textutil", "-convert", "txt", "-stdout", file["word"]], capture_output=True, text=True)
expect("Word: macOS can open it", [w for w in missing(opened.stdout.replace("\u2028", " ")) if w not in {"footnote", "style"}] if opened.returncode == 0 else [opened.stderr])

# ---- PDFs
def describe(path, *find):
    return json.loads(subprocess.run([f"{work}/describe", path, *find], capture_output=True, text=True, check=True).stdout)
for name in ["pdf", "latexpdf"]:
    if not os.path.exists(file[name]):
        expect(f"{name}: was made", ["no file"])
        continue
    pdf = describe(file[name], "return sum", "main.rs", "line 42")
    text = "\n".join(p["text"] for p in pdf["pages"])
    # Words may be hyphenated.
    expect(f"{name}: no words are missing, {len(pdf['pages'])} pages", missing(re.sub(r"[-\u00ad\u2010]\n", "", text)))
    expect(f"{name}: no heading is alone at the bottom of a page",
           [(i + 1, p["last"]) for i, p in enumerate(pdf["pages"]) if re.match(r"(Section|Heading) \d+$|The table$|Lists$|Diagrams$", p["last"].strip())])
    # The page header and footer are 18 points from the edge when printed.
    edge = 40 if name == "latexpdf" else 17
    expect(f"{name}: nothing runs off the page", [(i + 1, p["left"], p["right"], p["bottom"]) for i, p in enumerate(pdf["pages"])
                                                  if min(p["left"], p["right"]) < edge or p["bottom"] < 15])
    expect(f"{name}: code is monospaced", [f for f in pdf["fonts"].items() if not f[1] or any(not x.startswith("Menlo") for x in f[1])])
    if name == "pdf":
        expect("pdf: formulas are typeset", [t for t in ["velocityword", "∑", r"$\nope{1}$"] if t not in text]
               + ([] if b"+KaTeX_Main" in open(file[name], "rb").read() else ["no KaTeX fonts"]))
# 1.2 inches, except that punctuation may hang out a little.
expect("latexpdf: text stays inside the margins", [(i + 1, p["left"], p["right"]) for i, p in enumerate(pdf["pages"]) if min(p["left"], p["right"]) < 82])

# ---- LaTeX source, with only what was exported
source = file["latex"]
tex = open(source).read()
expect("latex: formulas are there, and what can't be is kept as written", [t for t in [r"$\frac{a}{b}$", r"\begin{formula}", r"\begin{aligned}p &= q", r"\$\textbackslash{}nope", r"\$\textbackslash{}def\textbackslash{}x\{\textbackslash{}input"] if t not in tex])
expect("latex: nothing in the note can read a file", re.findall(r"\\(?:input|def\\x)\b.*", tex))
expect("latex: images are next to it", [] if len(glob.glob(f"{work}/out/latex-export-images/*.*")) >= 6 else ["missing"])
run = subprocess.run(["/Library/TeX/texbin/xelatex", "-interaction=nonstopmode", "-halt-on-error", "-output-directory", work, os.path.basename(source)],
                     cwd=f"{work}/out", capture_output=True, text=True, errors="replace")
log = open(f"{work}/latex-export.log", errors="replace").read()
expect("latex: typesets as it is", [] if run.returncode == 0 else re.findall(r"^! .*", log, re.M))
expect("latex: no character is left out", sorted(set(re.findall(r"Missing character.*", log))))
expect("latex: nothing sticks out", [x for x in re.findall(r"Overfull \\hbox \((\d+)\.", log) if int(x) > 5])

report = open(f"{work}/vault/report.md").read().splitlines()
expect("mistakes are reported after each export", [r for r in report if not re.search(r"Kept as source: Line 3.*; Undefined control sequence: \\nope", r)])
expect("so are formulas that Word and LaTeX can't have", [r for r in report if ("can't be written for" in r) != r.startswith(("word", "latex"))])
sys.exit(failed)
