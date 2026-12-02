"""Timestamps that move only when the content does (D54).

A command that records when it took content from somewhere ("Information was fetched 2026-12-02
13:42 CET") builds the new text with the old timestamp line left as it is, and calls `finish_stamped`.
If nothing but the clock would change, the document is finished as checked; so `--check` passes,
rerunning changes nothing, and the timestamp means "content last changed at".
"""

def finish_stamped(ctx, doc, new, pattern, stamp):
    """Finish `doc`: `ctx.checked` if `new` equals its text, otherwise propose `new` with every match
    of `pattern` replaced by `stamp`.

    `new` must still contain the old timestamp. `pattern` should match the whole stamp, e.g.
    `r"(?m)^Information was fetched .*$"`. It fails if `new` changed but holds no stamp to update, as
    the document would silently keep a stale time.
    """
    if new == doc.text:
        ctx.checked(doc)
        return
    if re.search(pattern, new) == None:
        fail("no timestamp matching %s in %s" % (pattern, doc.path))
    ctx.propose(doc, re.sub(pattern, lambda m: stamp, new))
