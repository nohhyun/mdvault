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
    "## Lists\n", "3. third\n4. fourth\n   - nested\n     - deeper\n       - more\n         - still more\n           - deepest\n   \n   Second paragraph.\n",
    "- [x] ticked\n- [ ] open\n- [link] like text\n", "> A quote with **bold**.\n>\n> - and a list\n",
    "```python\ndef total(items):\n    \"\"\"Adds up ✅ \\end{codeblock} %.\"\"\"\n\n    return sum(price for _, price in items)  # " + "wide " * 25 + "\n```\n",
    "```\n├── src\n│   └── main.rs   → 여행\n└── README\n```\n",
    "## The table\n", "| Name | Nights | Price | Notes |\n|:--|--:|:-:|:--|\n" + "\n".join(
        f"| row{i}x | {i} | ${i * 37:,} | {text(4 + i % 17)} |" for i in range(60)) + "\n",
    "| Short | ✅ |\n|--|--|\n| [a] | * |\n| `x|y` | **b** |\n".replace("x|y", "x\\|y"),
    "| " + " | ".join(f"Col{i}" for i in range(8)) + " |\n" + "|--" * 8 + "|\n" + ("| " + " | ".join(text(5) for _ in range(8)) + " |\n") * 2,
    "---\n", "```text\n" + "\n".join(f"line {i}" for i in range(80)) + "\n```\n"]
out += [f"#### Heading {i}\n\n{text(40)}\n" for i in range(4)] + ["The very last words.\n"]
print("\n".join(out))
