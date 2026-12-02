"""Timestamps that move only when the content does (D54).

A command that records when it took content from somewhere ("Information was fetched 2026-12-02
13:42 CET") builds the new text with the old timestamp line left as it is, and calls `finish_stamped`.
If nothing but the clock would change, the document is finished as checked; so `--check` passes,
rerunning changes nothing, and the timestamp means "content last changed at".
"""

def finish_stamped(doc, new, pattern, stamp):
    """Finish `doc`: checked if `new` equals its text, otherwise propose `new` with every match of
    `pattern` replaced by `stamp`.

    `new` must still contain the old timestamp. `pattern` should match the whole stamp, e.g.
    `r"(?m)^Information was fetched .*$"`. The document fails if `new` changed but holds no stamp to
    update, as it would silently keep a stale time.
    """
    if new == doc.text:
        doc.checked()
        return
    if re.search(pattern, new) == None:
        doc.failed("no timestamp matching " + pattern)
        return
    doc.propose(re.sub(pattern, lambda m: stamp, new))
