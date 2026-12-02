"""Markdown helpers for larktools scripts, in plain Starlark.

The host knows no Markdown (D10). These helpers only locate things; a script builds the new text by
changing the lines it found and joining all lines again, so everything else stays byte-identical.

Work on lines: `lines = doc.text.split("\n")` and `"\n".join(lines)` round-trip exactly (larktools
gives `\n` line endings and restores CRLF on write).

Covered: ATX headings (`## Title`), fenced code blocks (``` and ~~~), GFM pipe tables. Not covered:
setext headings, indented code blocks, HTML blocks.
"""

def _indent(line):
    """Number of leading spaces."""
    n = 0
    for i in range(len(line)):
        if line[i] != " ":
            return n
        n += 1
    return n

def _run(s, ch):
    """Length of the run of `ch` at the start of `s`."""
    n = 0
    for i in range(len(s)):
        if s[i] != ch:
            return n
        n += 1
    return n

def fence_mask(lines):
    """A list of booleans, True for each line that is a fence line or inside a fenced code block.

    An unclosed fence runs to the end of the document, as in CommonMark.
    """
    mask = []
    fence_char = None
    fence_len = 0
    for line in lines:
        indent = _indent(line)
        rest = line[indent:]
        if fence_char == None:
            if indent < 4 and (rest.startswith("```") or rest.startswith("~~~")):
                fence_char = rest[0]
                fence_len = _run(rest, fence_char)
                mask.append(True)
            else:
                mask.append(False)
        else:
            mask.append(True)
            if indent < 4 and _run(rest, fence_char) >= fence_len and rest.strip(fence_char).strip() == "":
                fence_char = None
    return mask

def heading(line):
    """Parse an ATX heading line: struct(level, title, indent) or None.

    `title` is the text without the opening `#`s and without an optional closing sequence.
    """
    indent = _indent(line)
    if indent >= 4:
        return None
    rest = line[indent:]
    level = _run(rest, "#")
    if level < 1 or level > 6:
        return None
    after = rest[level:]
    if after != "" and not after.startswith(" ") and not after.startswith("\t"):
        return None
    title = after.strip()
    stripped = title.rstrip("#")
    if stripped == "":
        title = ""
    elif stripped != title and (stripped.endswith(" ") or stripped.endswith("\t")):
        title = stripped.rstrip()
    return struct(level = level, title = title, indent = indent)

def headings(lines):
    """All ATX headings outside fenced code: a list of struct(index, level, title, indent).

    `index` is the 0-based line index.
    """
    mask = fence_mask(lines)
    result = []
    for i in range(len(lines)):
        if mask[i]:
            continue
        h = heading(lines[i])
        if h != None:
            result.append(struct(index = i, level = h.level, title = h.title, indent = h.indent))
    return result

def split_row(line):
    """The cells of a pipe-table row, stripped. A `\\|` stays in the cell as `\\|`.

    Leading and trailing pipes are optional, as in GFM.
    """
    s = line.strip()
    if s.startswith("|"):
        s = s[1:]
    if s.endswith("|") and not s.endswith("\\|"):
        s = s[:-1]
    cells = []
    cell = ""
    escaped = False
    for i in range(len(s)):
        c = s[i]
        if escaped:
            cell += c
            escaped = False
        elif c == "\\":
            cell += c
            escaped = True
        elif c == "|":
            cells.append(cell.strip())
            cell = ""
        else:
            cell += c
    cells.append(cell.strip())
    return cells

def delimiter_alignments(line):
    """For a table delimiter row (`|:--|--:|`), the alignment of each column ("left", "right",
    "center" or None); None if `line` is not a delimiter row."""
    if "-" not in line:
        return None
    result = []
    for cell in split_row(line):
        if cell == "":
            return None
        left = cell.startswith(":")
        right = cell.endswith(":")
        core = cell
        if left:
            core = core[1:]
        if right and core != "":
            core = core[:-1]
        if core == "" or core.strip("-") != "":
            return None
        if left and right:
            result.append("center")
        elif left:
            result.append("left")
        elif right:
            result.append("right")
        else:
            result.append(None)
    return result

def tables(lines):
    """All GFM pipe tables outside fenced code: a list of struct(start, end, alignments).

    `start` is the header line index, `end` the index after the last row. A table is a line with a
    pipe, followed by a delimiter row with the same number of cells, followed by rows up to the
    first blank line, line without a pipe, or fence.
    """
    mask = fence_mask(lines)
    result = []
    i = 0
    n = len(lines)
    for _ in range(n):
        if i + 1 >= n:
            break
        if mask[i] or mask[i + 1] or "|" not in lines[i]:
            i += 1
            continue
        aligns = delimiter_alignments(lines[i + 1])
        if aligns == None or len(aligns) != len(split_row(lines[i])):
            i += 1
            continue
        end = i + 2
        for j in range(i + 2, n):
            if mask[j] or lines[j].strip() == "" or "|" not in lines[j]:
                break
            end = j + 1
        result.append(struct(start = i, end = end, alignments = aligns))
        i = end
    return result
