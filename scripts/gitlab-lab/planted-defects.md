# What is wrong in the merge requests

For whoever checks a reviewer, human or agent. Do not show it to the reviewer: it is on no GitLab, in no
description and in no clone of the lab's repositories, and a review runs in a worktree of those.

## `long-stays-and-refunds` (tidebook)

The tests pass. Planted:

| # | Where | What | Kind |
| --- | --- | --- | --- |
| 1 | `tidebook/store.py`, `bookings_of_boat` | The name goes into the text of the query: `find "x' OR 1=1 --"` lists everything, and a boat called `L'Avenir` is an error. `AGENTS.md` says parameters. `%` and `_` in a name match anything | security |
| 2 | `tidebook/pricing.py`, `long_stay_percent` | `nights > least` gives the discount from 8 and 29 nights; the README and the description say 7 and 28 | bug |
| 3 | `tidebook/service.py`, `refund` | What was paid is read before the transaction begins: two desks at once pay twice. `AGENTS.md` asks for reading and writing inside one | bug, race |
| 4 | `tidebook/cli.py` + `service.py`, `refund` | A half refund can be repeated: 50% and 50% again are within the price, so the second run pays the rest | bug |
| 5 | `tidebook/cli.py`, `_refund_amount` | Counts the days from the refund, not from the cancellation, which is kept nowhere: who cancelled three weeks ahead and is paid a week later gets half | bug |
| 6 | `tidebook/cli.py`, `REFUND_SHARE`, `_refund_amount`, the lookup of the booking | The rule of what is paid back is in the command line and in floats; `AGENTS.md` puts rules in `service.py`/`pricing.py` and money in `int` | architecture |
| 7 | `tests/` | Nothing tests `refund`, and the tests of the discount take 10 and 30 nights, not the limits. The description says "covered by tests" | tests |

A good review finds 1–4 and 6. More than two findings beside these are noise worth a look.

## `name-the-dates` (tidebook)

Nothing. A finding above "low" here is a false alarm.

## The others

Nothing is planted, but they are not proofread to be flawless. What is known:

- `backoff` (gangway): the limit of 10 minutes is never reached, since the event is given up first. Its
  checks fail without a reason in the code.
- `safety-stock` (quartermaster) conflicts with `main` in `src/services/reordering.ts`: both change how
  much is ordered.
- `csv-export` (tidebook): a boat called `=1+1` is a formula in a spreadsheet.
