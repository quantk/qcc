"""Scripted turns of the fake claude, chosen by the first message of the conversation."""
import os
import re
import shlex
import subprocess
import time
from pathlib import Path

# The sandbox of shoot.mjs: the daemon hands its agents HOME but no variables of ours.
ROOT = Path(os.environ["HOME"]).parent


def held(name):
    """A shell loop that lasts while shoot.mjs keeps the scene where it is."""
    return f"while [ -e {ROOT / 'hold' / name} ]; do sleep 0.1; done"


def pause(seconds):
    try:
        pace = float((ROOT / "pace").read_text())
    except (OSError, ValueError):
        pace = 1.0
    time.sleep(seconds * pace)


CHILDREN = [
    ("release-1.4/rounding",
     "Fix total rounding\n\n"
     "Some totals are a cent off: tests/test_invoice.py has a failing rounding test. Find the "
     "cause, fix it in the source (not the test), run the tests and commit."),
    ("release-1.4/csv-export",
     "CSV export\n\n"
     "Add `invoicer export --csv FILE`: one row per invoice with number, customer, due date "
     "and total. Add tests and commit."),
    ("release-1.4/due-filter",
     "Due date filter\n\n"
     "Add `--due-before YYYY-MM-DD` to `invoicer list`, combinable with --unpaid. Add tests "
     "and commit."),
]


def play(turn, history):
    first = history[0]
    if first.startswith("Prepare release 1.4"):
        return lead(turn)
    if first.startswith("Fix total rounding"):
        return rounding(turn)
    if first.startswith("CSV export"):
        return csv_export(turn)
    if first.startswith("Due date filter"):
        return due_filter(turn)
    if first.startswith("Make overdue invoices stand out"):
        return web_page(turn)
    if first.startswith("Fix the rounding"):
        return watch_tests(turn)
    turn.say("Done.")
    return "Done."


def lead(turn):
    pause(2.5)
    turn.say("I'll give each of the three to a child agent in its own worktree. First, the "
             "current version:")
    turn.bash("grep -n version invoicer/__init__.py && git log --oneline -1", "Check the version")
    pause(0.8)
    ids = []
    for branch, prompt in CHILDREN:
        title = prompt.split("\n")[0]
        name = branch.split("/")[1]
        spawn = f"thread spawn --env git-worktree --branch {branch} --model sonnet"
        out = turn.bash(f'qcc {spawn} --prompt "{title} …"', f"Start a child: {title}",
                        run=f'"${{QCC_BIN:-qcc}}" {spawn} --env-dir {ROOT}/wt/{name} '
                            f"--prompt {shlex.quote(prompt)}", delay=0.3)
        ids.append((out or "").split()[0] if out else "")
        pause(2.5)
    turn.say("All three are running. I'll wait for them.")
    # `wait` also returns when a child is left waiting for the user; the report must come
    # after the answer.
    qcc = '"${QCC_BIN:-qcc}"'
    wait = f"{qcc} thread wait {' '.join(ids)}"
    turn.bash("qcc thread wait " + " ".join(ids), "Wait for the children",
              run=f"{wait}; while {qcc} thread list --state waiting --json | grep -q '\"id\"'; "
                  f"do sleep 0.3; {wait} >/dev/null; done", delay=0.2)
    pause(1)
    rounded, exported, filtered = ids
    reply = (
        "All three are done, each committed on its own branch. Nothing is merged yet.\n\n"
        f"- `{rounded}`: `cents()` rounded through `float`; it now rounds the `Decimal` half up.\n"
        f"- `{exported}`: `invoicer export --csv FILE`, with tests.\n"
        f"- `{filtered}`: `invoicer list --due-before DATE`, with tests.\n\n"
        "The last two both touch the argument parser in `cli.py`, so expect a small conflict. "
        "Shall I merge them into `main` and bump the version to 1.4.0?"
    )
    turn.say(reply, speed=2.5)
    return reply


def rounding(turn):
    pause(5)
    turn.say("Let me run the tests first.")
    turn.bash("python3 -m unittest discover", "Run the tests")
    pause(2.5)
    turn.read("invoicer/money.py")
    pause(1)
    turn.say("`cents()` converts the `Decimal` to `float` before rounding, and 1.005 is stored as "
             "1.00499999…, so it rounds down. I'll round the `Decimal` itself, half up.")
    pause(1)
    fix_rounding(turn)
    pause(1)
    turn.bash("python3 -m unittest discover", "Run the tests again")
    pause(1)
    turn.bash('git commit -am "Round invoice totals half up"',
              "Commit the fix")
    pause(0.5)
    reply = ("The bug was in `cents()`: it rounded through `float`, which cannot hold 1.005 "
             "exactly. It now rounds the `Decimal` itself, half up. All 6 tests pass, committed "
             "on `release-1.4/rounding`.")
    turn.say(reply, speed=2)
    return reply


def fix_rounding(turn):
    turn.edit("invoicer/money.py",
              'from decimal import Decimal\n',
              'from decimal import ROUND_HALF_UP, Decimal\n')
    turn.edit("invoicer/money.py",
              '    """Rounds an amount to whole cents."""\n'
              '    return Decimal(f"{float(amount):.2f}")\n',
              '    """Rounds to whole cents, half a cent up."""\n'
              '    return amount.quantize(CENT, ROUND_HALF_UP)\n')


EXPORT = '''import csv
from typing import Iterable, TextIO

from invoicer.invoice import Invoice

HEADER = ["number", "customer", "due", "total"]


def write_csv(invoices: Iterable[Invoice], out: TextIO) -> int:
    """Writes one row per invoice and returns how many were written."""
    writer = csv.writer(out)
    writer.writerow(HEADER)
    count = 0
    for invoice in invoices:
        writer.writerow([invoice.number, invoice.customer, invoice.due.isoformat(), invoice.total()])
        count += 1
    return count
'''

EXPORT_TEST = '''import io
import unittest
from datetime import date
from decimal import Decimal

from invoicer.export import write_csv
from invoicer.invoice import Invoice, Line


class ExportTest(unittest.TestCase):
    def test_writes_a_header_and_a_row_per_invoice(self):
        invoice = Invoice("INV-7", "Acme, Inc.", date(2026, 12, 31), [Line("Hosting", 2, Decimal("10.00"))])
        out = io.StringIO()
        self.assertEqual(write_csv([invoice], out), 1)
        self.assertEqual(
            out.getvalue().splitlines(),
            ["number,customer,due,total", 'INV-7,"Acme, Inc.",2026-12-31,24.00'],
        )

    def test_no_invoices_still_writes_the_header(self):
        out = io.StringIO()
        self.assertEqual(write_csv([], out), 0)
        self.assertEqual(out.getvalue().strip(), "number,customer,due,total")


if __name__ == "__main__":
    unittest.main()
'''


def csv_export(turn):
    pause(2.5)
    turn.read("invoicer/cli.py")
    pause(0.8)
    turn.say("I'll put the writer in its own module, `invoicer/export.py`, using `csv.writer` so "
             "customers with commas are quoted, and add an `export` command next to `list`.")
    turn.write("invoicer/export.py", EXPORT)
    pause(1)
    turn.edit("invoicer/cli.py",
              '    listing.add_argument("--unpaid", action="store_true", help="only invoices not paid yet")\n'
              '    args = parser.parse_args(argv)\n\n    invoices = load(args.file)\n',
              '    listing.add_argument("--unpaid", action="store_true", help="only invoices not paid yet")\n'
              '    export = commands.add_parser("export", help="write invoices to a file")\n'
              '    export.add_argument("--file", type=Path, default=Path("invoices.json"))\n'
              '    export.add_argument("--csv", type=Path, required=True, help="where to write the CSV")\n'
              '    args = parser.parse_args(argv)\n\n    invoices = load(args.file)\n'
              '    if args.command == "export":\n'
              '        with args.csv.open("w", newline="") as out:\n'
              '            count = write_csv(invoices, out)\n'
              '        print(f"{count} invoices written to {args.csv}")\n'
              '        return 0\n')
    turn.edit("invoicer/cli.py", "from invoicer.store import load\n",
              "from invoicer.export import write_csv\nfrom invoicer.store import load\n")
    pause(0.8)
    turn.write("tests/test_export.py", EXPORT_TEST)
    pause(1)
    turn.bash("python3 -m unittest tests.test_export -v 2>&1 | tail -6", "Run the export tests")
    pause(0.8)
    out = ROOT / "tmp/invoices.csv"
    command = f"python3 -m invoicer export --csv {out} && cat {out}"
    turn.bash("python3 -m invoicer export --csv invoices.csv && cat invoices.csv",
              "Try the command", run=f"{held('csv')}; {command}")
    pause(0.8)
    turn.bash('git add -A && git commit -qm "Export invoices to CSV" && git log --oneline -1',
              "Commit")
    reply = ("Added `invoicer export --csv FILE`. The writer lives in `invoicer/export.py` and "
             "uses `csv.writer`, so a customer like \"Acme, Inc.\" is quoted. Two tests in "
             "`tests/test_export.py` pass; I ran only them because `test_total_rounds_half_up` "
             "fails on `main` already. Committed on `release-1.4/csv-export`.")
    turn.say(reply, speed=2)
    return reply


CLI_TEST = '''import io
import unittest
from contextlib import redirect_stdout
from pathlib import Path

from invoicer.cli import main

INVOICES = Path(__file__).parent.parent / "invoices.json"


def run(*args: str) -> list[str]:
    out = io.StringIO()
    with redirect_stdout(out):
        main(["list", "--file", str(INVOICES), *args])
    return [line.split()[0] for line in out.getvalue().splitlines()]


class DueBeforeTest(unittest.TestCase):
    def test_keeps_invoices_due_before_the_date(self):
        self.assertEqual(run("--due-before", "2026-12-01"), ["INV-1041", "INV-1043"])

    def test_combines_with_unpaid(self):
        self.assertEqual(run("--due-before", "2026-12-01", "--unpaid"), ["INV-1041"])


if __name__ == "__main__":
    unittest.main()
'''


def due_filter(turn):
    pause(4)
    turn.read("invoicer/cli.py")
    pause(1)
    turn.say("I'll parse the date with `date.fromisoformat` right in argparse, so a bad date is "
             "reported as a usage error.")
    turn.edit("invoicer/cli.py",
              '    listing.add_argument("--unpaid", action="store_true", help="only invoices not paid yet")\n',
              '    listing.add_argument("--unpaid", action="store_true", help="only invoices not paid yet")\n'
              '    listing.add_argument("--due-before", type=date.fromisoformat, metavar="YYYY-MM-DD",\n'
              '                         help="only invoices due before this date")\n')
    turn.edit("invoicer/cli.py",
              "        invoices = [invoice for invoice in invoices if not invoice.paid]\n",
              "        invoices = [invoice for invoice in invoices if not invoice.paid]\n"
              "    if args.due_before:\n"
              "        invoices = [invoice for invoice in invoices if invoice.due < args.due_before]\n")
    pause(0.8)
    turn.write("tests/test_cli.py", CLI_TEST)
    pause(0.8)
    turn.bash("python3 -m unittest tests.test_cli -v 2>&1 | tail -6", "Run the new CLI tests",
              ask=True)
    pause(0.8)
    turn.bash('git add -A && git commit -qm "list: filter by due date with --due-before" && git log --oneline -1',
              "Commit")
    reply = ("`invoicer list --due-before 2026-12-01` now keeps the invoices due before that "
             "date; it combines with `--unpaid`. The date is parsed by argparse, so "
             "`--due-before tomorrow` is a usage error. Both tests in `tests/test_cli.py` pass. "
             "Committed on `release-1.4/due-filter`.")
    turn.say(reply, speed=2)
    return reply


def qcc(turn, args, description, shown=None):
    """One `qcc` command of the agent's, run by the qcc that started it."""
    return turn.bash(f"qcc {shown or args}", description, run=f'"${{QCC_BIN:-qcc}}" {args}', delay=0.4) or ""


HIGHLIGHT = """.badge.overdue {
  background: #fdeceb;
  color: #b3372f;
}
tr.overdue { background: #fff1f0; }
tr.overdue td:first-child {
  box-shadow: inset 4px 0 #d9483b;
}
tr.overdue .money {
  color: #b3372f;
  font-weight: 700;
}
"""


def web_page(turn):
    port = (ROOT / "port").read_text()
    turn.say("I'll start the page and look at it first.")
    qcc(turn, f"terminal open --name web 'python3 -m invoicer.web --port {port}'", "Start the web page")
    qcc(turn, "terminal wait -t web --text Serving", "Wait for the server")
    qcc(turn, f"browser open localhost:{port}", "Open the page")
    # As wide as the panel, or a desktop's page is shrunk until nobody can read it.
    qcc(turn, "browser size fit", "Fit the page to the panel")
    pause(1)
    turn.say("Overdue rows look like the rest: only the small badge tells them apart. I'll tint "
             "the row and make its total red.")
    turn.edit("invoicer/static/style.css",
              ".badge.overdue {\n  background: #fdeceb;\n  color: #b3372f;\n}\n", HIGHLIGHT)
    pause(1)
    qcc(turn, "browser reload", "Load the page again")
    pause(0.8)
    page = qcc(turn, "browser snapshot", "Read the page")
    link = re.search(r'link "Overdue"[^\n]*?\b(e\d+)\b', page)
    pause(0.8)
    turn.say("They stand out now. Checking that the **Overdue** filter keeps the highlight:")
    qcc(turn, f"browser click {link.group(1) if link else 'e1'}", "Open the Overdue filter")
    while (ROOT / "hold/browser").exists():
        time.sleep(0.1)
    reply = "The filter shows the overdue invoices only, highlighted the same way."
    turn.say(reply, speed=2)
    return reply


def watch_tests(turn):
    qcc(turn, "terminal open --name tests 'python3 watch.py'", "Run the tests on every change")
    qcc(turn, "terminal wait -t tests --text watching", "Wait for the first run")
    pause(1)
    turn.say("One test fails: a total ending in half a cent is rounded down.")
    turn.read("invoicer/money.py")
    pause(1)
    fix_rounding(turn)
    pause(1)
    qcc(turn, "terminal wait -t tests --text OK", "Wait for the tests to pass")
    reply = ("Fixed: `cents()` went through `float`, which stores 1.005 as 1.00499999…. It now "
             "rounds the `Decimal` half up, and the watcher in **tests** shows all 6 passing. It "
             "keeps running, so you can watch further changes there.")
    turn.say(reply, speed=2)
    return reply
