"""Writes the note that export-test.sh exports, with everything that has gone wrong or might."""
import random
random.seed(1)
words = "winter morning snow village lunch library ticket river quiet mountain evening bakery path weather family".split()
text = lambda n: " ".join(random.choice(words) for _ in range(n)).capitalize() + "."
out = ["# Export & Test: 100% of_it #1\n", text(90) + "\n", "![A picture](pic.png)\n", "![Photo](photo.heic)\n", "![Drawing](drawing.svg)\n",
    "Small ![inline](drawing.svg) picture, a [web link](https://example.com/a_b?x=1&y=%20#z), [another note](other.md), "
    "[the table](#the-table), **bold _both_**, ~~gone~~, `inline_code --x \"q\"`, 2 < 3 > 1 & $5 {braces} \\\\input{/etc/passwd} ~ ^.\n",
    "Status: ✅ done, 🔴 stop, 👩‍👩‍👧 family, 🇰🇷 Korea, ⚠️ care, → next, ≈ 5, ≥ 3, ⅔, ★, ₩1,000, “quoted” — and… π.\n",
    "여행 계획은 매년 겨울에 다시 확인합니다. **굵은 글씨**와 `코드 code`.[^k]\n", "[^k]: Footnote with *style* and `code`, 100%.\n",
    "[bracket] at the start, and a long path /Users/someone/" + "very_long_folder-name/" * 8 + "end.md\n",
    # Slides a word that can't be hyphenated past the end of the line.
    *(f"- {'a' * n} the scope `https://mail.google.com/`, `NSWorkspace.shared.open(_:)` and `is:unread`/`is:read`/`is:flagged`/`is:open`, notes/2026-09-13-review.md or `user=<email>auth=Bearer` too." for n in range(1, 30, 2)), "",
    "## Lists\n", "3. third\n4. fourth\n   - nested\n     - deeper\n       - more\n         - still more\n           - deepest\n   \n   Second paragraph.\n",
    "- [x] ticked\n- [ ] open\n- [link] like text\n", "> A quote with **bold**.\n>\n> - and a list\n",
    "```python\ndef total(items):\n    \"\"\"Adds up ✅ \\end{codeblock} %.\"\"\"\n\n    return sum(price for _, price in items)  # " + "wide " * 25 + "\n```\n",
    "```\n├── src\n│   └── main.rs   → 여행\n└── README\n```\n",
    "```\n┌" + "─" * 105 + "┐\n│ " + "wide diagram".ljust(104) + "│\n└" + "─" * 105 + "┘\n```\n",
    "## Diagrams\n", "```mermaid\nflowchart LR\n  A[여행] -->|go| B{Really?}\n  click A \"https://example.com\"\n```\n", "Under the drawing.\n",
    "```mermaid\nflowchart TD\n" + "\n".join(f"  n{i} --> n{i + 1}" for i in range(30)) + "\n```\n",
    "```mermaid\nsequenceDiagram\n  Alice->>Bob: x\n  mistake here\n```\n",
    # The test looks at this section by itself, up to the next heading.
    "## Formulas with $E = mc^2$\n", r"Inline $\frac{a}{b}$, $\text{velocityword} \le 5$ and a mistake $\nope{1}$." + "\n",
    r"Not in Word or LaTeX: $\cancel{x}$ and $\def\x{\input{/etc/hosts}}z$." + "\n",
    r"$$\left\{ \hat x, \overline{ab}, \mathbf{v} \in \mathbb{R}^n \middle| \lim_{n \to \infty} \sin^2 n \right\} \xrightarrow{f} \begin{cases} \sqrt[3]{x} & \text{if 속도 $} > 0 \\ \binom{n}{k} & \text{else} \end{cases}$$".replace(" $}", "}") + "\n",
    r"$$\begin{pmatrix} a_{11} & \cdots & a_{1n} \\ \vdots & \ddots & \vdots \\ a_{m1} & \cdots & a_{mn} \end{pmatrix} \quad \underbrace{a + b}_{c} \quad \boxed{\oint_C f}$$" + "\n", "It costs $5-$10 or US$5 and US$6.\n",
    "$$\n\\begin{aligned}\nf(x) &= \\sum_{n=0}^{\\infty} \\frac{x^n}{n!} \\\\\n     &= \\int_0^1 \\sqrt{x^2 + 1}\\,dx\n\\end{aligned}\n$$\n",
    "$$" + " + ".join(f"a_{{{i}}} x^{{{i}}}" for i in range(40)) + "$$\n",
    "- item $x_i$\n\n  $$\\begin{pmatrix} 1 & 2 \\\\ 3 & 4 \\end{pmatrix}$$\n\n| Rule | Formula |\n|--|--|\n| norm | $\\|v\\|$ |\n\n> Quoted $y$[^m]\n\n[^m]: Footnote $z^2$.\n",
    r"$$\begin{align} p &= q + r \nonumber \\ &= s \end{align}$$" + "\n",
    "## The table\n", "| Name | Nights | Price | Notes |\n|:--|--:|:-:|:--|\n" + "\n".join(
        f"| row{i}x | {i} | ${i * 37:,} | {text(4 + i % 17)} |" for i in range(60)) + "\n",
    "| School | Admit | " + " | ".join("CS CompE EE ME Aero Civil Chem EBME Math Physics Arch Design".split()) + " |\n" + "|--" * 14 + "|\n"
    + "".join("| Massachusetts Tech | 11% | " + " | ".join(f"{100 + i * 9 + j}k" for j in range(12)) + " |\n" for i in range(4)),
    *("| Model | Maker | License | Notes |\n|--|--|--|--|\n| Lag-Llama | " + "manufacturingworkshops"[:n] + " | Apache 2.0 | " + "Generative and probabilistic "[:12 + 2 * n] + " |\n" for n in range(4, 24, 3)),
    "| Short | ✅ |\n|--|--|\n| [a] | * |\n| `x|y` | **b** |\n".replace("x|y", "x\\|y"),
    "| " + " | ".join(f"Col{i}" for i in range(8)) + " |\n" + "|--" * 8 + "|\n" + ("| " + " | ".join(text(5) for _ in range(8)) + " |\n") * 2,
    "---\n", "```text\n" + "\n".join(f"line {i}" for i in range(80)) + "\n```\n"]
# Page breaks in many places, each just after a heading.
follows = ["| a | b |\n|--|--|\n" + "| x | y |\n" * 4, "```\n" + "code\n" * 5 + "```\n", "- item\n" * 4]
for i in range(36):
    out += [text(20 + i * 7 % 50) + "\n", f"## Section {i}\n", follows[i % 3]]
out += [f"#### Heading {i}\n\n{text(40)}\n" for i in range(4)] + ["The very last words.\n"]
print("\n".join(out))
