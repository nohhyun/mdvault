"""Writes the note that print-test.sh prints: many page breaks in different places."""
words = ("The morning is for the long runs on the north side where snow stays cold and queues are short until ten "
         "after that extraordinary conditions fill the lower lifts and international visitors arrive so it is better "
         "to stop for something warm than to stand in line of course").split()
out = ["# Printing Test\n"]
passages = iter(range(1000))
def text(start, count):
    """Ends in a word that is nowhere else, so that a missing passage is noticed."""
    return " ".join(words[(start + i) % len(words)] for i in range(count)).capitalize() + f" end{next(passages):03}."
for n in range(1, 41):
    out.append(f"{'#' * (2 + n % 2)} Heading {n:02}\n")
    if n % 10 == 4:
        out.append("\n".join(f"- item {n}-{i} {text(i, 6)}" for i in range(12)) + "\n")
    elif n % 10 == 7:
        out.append("| Name | Count | Remark |\n|:--|--:|:--|\n" + "\n".join(
            f"| row{n}x{i} | {i * 37} | {text(i * 3, 9 + i % 14)} |" for i in range(18)) + "\n")
    elif n % 10 == 9:
        out.append("```js\nconst answer = 42; // " + "wide " * 30 + "\n```\n")
    out.append(text(n * 5, 45 + n * 13 % 70) + "\n")
out.append("여행 계획은 매년 겨울에 다시 확인합니다. 숙소와 도로 상황을 미리 살펴보세요.\n")
out.append("Averylongaddress" + "/without/any/spaces" * 12 + "\n")
out.append("The very last words.\n")
print("\n".join(out))
