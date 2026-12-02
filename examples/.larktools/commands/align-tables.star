"""Align the columns of Markdown pipe tables in the source.

Pads every cell to its column's width (display width, so CJK and emoji line up), honours the
column alignment of the delimiter row (`:--`, `:-:`, `--:`), and keeps the table's indentation.
Tables inside fenced code are left alone. A row with more cells than the header is left as it is
and reported, because GFM would drop the extra cells and aligning could hide that.

Options:
  --check-only   do not align; only warn about rows with too many cells

Access level 1: reads and changes only the documents given.
"""

load("markdown.star", "split_row", "tables")

def _pad(cell, width, align):
    gap = width - display_width(cell)
    if align == "right":
        return " " * gap + cell
    if align == "center":
        left = gap // 2
        return " " * left + cell + " " * (gap - left)
    return cell + " " * gap

def _delimiter(width, align):
    if align == "center":
        return ":" + "-" * (width - 2) + ":"
    if align == "left":
        return ":" + "-" * (width - 1)
    if align == "right":
        return "-" * (width - 1) + ":"
    return "-" * width

def align(lines, table):
    """The aligned lines of `table`, or None if a row has too many cells."""
    aligns = table.alignments
    ncols = len(aligns)
    rows = []
    for i in range(table.start, table.end):
        if i == table.start + 1:
            rows.append(None)  # the delimiter row, rebuilt below
            continue
        cells = split_row(lines[i])
        if len(cells) > ncols:
            return None
        rows.append(cells + [""] * (ncols - len(cells)))
    widths = [3] * ncols
    for cells in rows:
        if cells == None:
            continue
        for c in range(ncols):
            w = display_width(cells[c])
            if w > widths[c]:
                widths[c] = w
    indent = " " * (len(lines[table.start]) - len(lines[table.start].lstrip(" ")))
    out = []
    for cells in rows:
        if cells == None:
            parts = [_delimiter(widths[c], aligns[c]) for c in range(ncols)]
        else:
            parts = [_pad(cells[c], widths[c], aligns[c]) for c in range(ncols)]
        out.append(indent + "| " + " | ".join(parts) + " |")
    return out

def main(ctx, docs):
    ctx.accept("UTF-8")
    check_only = ctx.options.get("check-only", False) == True
    for doc in docs:
        lines = doc.text.split("\n")
        for t in tables(lines):
            aligned = align(lines, t)
            if aligned == None:
                ctx.warn("table row with more cells than the header; table left unaligned", doc, t.start + 1)
            elif not check_only:
                for k in range(len(aligned)):
                    lines[t.start + k] = aligned[k]
        if not check_only:
            ctx.replace(doc, "\n".join(lines))
