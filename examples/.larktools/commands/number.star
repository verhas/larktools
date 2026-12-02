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

def _int(ctx, name, value):
    if not value.isdigit():
        fail("--%s: not a number: %s" % (name, value))
    return int(value)

def _levels(ctx):
    spec = ctx.options.get("levels", "2-6")
    parts = spec.split("-")
    if len(parts) == 1:
        lo = _int(ctx, "levels", parts[0])
        hi = lo
    elif len(parts) == 2:
        lo = _int(ctx, "levels", parts[0])
        hi = _int(ctx, "levels", parts[1])
    else:
        fail("--levels: expected N or N-M, got " + spec)
    if lo < 1 or hi > 6 or lo > hi:
        fail("--levels: expected 1 <= N <= M <= 6, got " + spec)
    return lo, hi

def _is_number(word):
    """A heading number this command writes: digits separated and ended by dots."""
    if not word.endswith("."):
        return False
    for part in word[:-1].split("."):
        if not part.isdigit():
            return False
    return True

def strip_number(title):
    words = title.split(" ", 1)
    if _is_number(words[0]):
        return words[1].lstrip() if len(words) > 1 else ""
    return title

def main(ctx, docs):
    ctx.accept("UTF-8")
    lo, hi = _levels(ctx)
    start = _int(ctx, "start", ctx.options.get("start", "1"))
    remove = ctx.options.get("remove", False) == True
    per_file = ctx.options.get("per-file", False) == True
    counters = [0] * (hi - lo + 1)
    counters[0] = start - 1
    for doc in docs:
        if per_file:
            counters = [0] * (hi - lo + 1)
            counters[0] = start - 1
        lines = doc.text.split("\n")
        for h in headings(lines):
            if h.level < lo or h.level > hi:
                continue
            depth = h.level - lo
            counters[depth] += 1
            for k in range(depth + 1, len(counters)):
                counters[k] = 0
            for k in range(depth):
                if counters[k] == 0:
                    ctx.warn("level %d heading without a level %d heading above it" % (h.level, lo + k), doc, h.index + 1)
            title = strip_number(h.title)
            if not remove:
                number = ".".join([str(c) for c in counters[:depth + 1]]) + "."
                title = number + " " + title if title != "" else number
            lines[h.index] = " " * h.indent + "#" * h.level + " " + title
        ctx.replace(doc, "\n".join(lines))
