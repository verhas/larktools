"""Number the headings of Markdown documents: 1., 1.1., 1.1.1., …

Numbering continues across the documents in argument order, so a book kept one chapter per file is
numbered as one: `larktools number docs/*.md`. Existing numbers (a first word like `2.` or `1.3.`)
are replaced, so running it again changes nothing. Headings inside fenced code are ignored.

Options:
  --levels=2-4   heading levels to number (default 2-6; a level-1 title stays unnumbered)
  --start=N      number of the first top-level heading (default 1)
  --per-file     restart numbering in every document
  --remove       remove the numbers instead of setting them

Access level 1: reads and changes only the documents given.
"""

load("markdown.star", "headings")

def _levels(spec):
    parts = spec.split("-")
    if len(parts) > 2 or not all([p.isdigit() for p in parts]):
        fail("--levels=" + spec + ": give a heading level N or a range N-M, for example --levels=2-4")
    lo = int(parts[0])
    hi = int(parts[-1])
    if lo < 1 or hi > 6 or lo > hi:
        fail("--levels=" + spec + ": Markdown heading levels are 1 to 6; give N-M with N <= M, for example --levels=2-4")
    return lo, hi

def _is_number(word):
    """A heading number this command writes: digits separated and ended by dots."""
    if not word.endswith("."):
        return False
    return all([part.isdigit() for part in word[:-1].split(".")])

def strip_number(title):
    words = title.split(" ", 1)
    if _is_number(words[0]):
        return words[1].lstrip() if len(words) > 1 else ""
    return title

def main(ctx, docs):
    ctx.accept("UTF-8")
    lo, hi = _levels(ctx.option("levels", "2-6"))
    start = ctx.option("start", 1)
    remove = ctx.option("remove", False)
    per_file = ctx.option("per-file", False)
    counters = [0] * (hi - lo + 1)
    counters[0] = start - 1
    for doc in docs:
        if per_file:
            counters = [0] * (hi - lo + 1)
            counters[0] = start - 1
        lines = doc.lines
        for h in headings(lines):
            if h.level < lo or h.level > hi:
                continue
            depth = h.level - lo
            counters[depth] += 1
            for k in range(depth + 1, len(counters)):
                counters[k] = 0
            for k in range(depth):
                if counters[k] == 0:
                    doc.warn("level %d heading without a level %d heading above it" % (h.level, lo + k), h.index + 1)
            title = strip_number(h.title)
            if not remove:
                number = ".".join([str(c) for c in counters[:depth + 1]]) + "."
                title = number + " " + title if title != "" else number
            lines[h.index] = " " * h.indent + "#" * h.level + " " + title
        doc.propose("\n".join(lines))
