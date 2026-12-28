---
name: commit-style
description: How I like commit messages: imperative, one logical change, why in the body.
---

# Commit messages

One logical change per commit. If the summary needs "and", it is two commits.

## Summary line

- Imperative mood, no trailing period: `Round invoice totals half up`.
- At most 72 characters; name the user-visible effect, not the file.

## Body

Say **why**, not what: the diff already shows what changed.

- The bug or the request that led here, in a sentence or two.
- Anything a reviewer would otherwise ask: a trade-off, a follow-up left for later.

```text
Round invoice totals half up

1.005 as a float is 1.00499999…, so totals
ending in half a cent were rounded down.
```
