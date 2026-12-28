#!/usr/bin/env bash
# Makes the demo project of the screenshots: a small invoicing tool with a failing
# rounding test, a web page and a test watcher.
#
#   make-project.sh DIR
set -euo pipefail
root=${1:?usage: make-project.sh DIR}
rm -rf "$root"; mkdir -p "$root/invoicer" "$root/tests"
cd "$root"
cat > README.md <<'MD'
# invoicer

A small command-line tool that keeps invoices and tells you what is overdue.

```sh
python3 -m invoicer list --unpaid
```
MD
cat > invoicer/__init__.py <<'PY'
"""Invoices, their totals and the command line around them."""

__version__ = "1.3.2"
PY
cat > invoicer/money.py <<'PY'
from decimal import Decimal


CENT = Decimal("0.01")


def cents(amount: Decimal) -> Decimal:
    """Rounds an amount to whole cents."""
    return Decimal(f"{float(amount):.2f}")
PY
cat > invoicer/invoice.py <<'PY'
from dataclasses import dataclass, field
from datetime import date
from decimal import Decimal

from invoicer.money import cents


@dataclass
class Line:
    description: str
    quantity: int
    unit_price: Decimal


@dataclass
class Invoice:
    number: str
    customer: str
    due: date
    lines: list[Line] = field(default_factory=list)
    discount: Decimal = Decimal("0")
    tax_rate: Decimal = Decimal("0.20")
    paid: bool = False

    def subtotal(self) -> Decimal:
        return sum((line.quantity * line.unit_price for line in self.lines), Decimal("0"))

    def total(self) -> Decimal:
        discounted = self.subtotal() * (1 - self.discount)
        return cents(discounted * (1 + self.tax_rate))

    def is_overdue(self, today: date) -> bool:
        return not self.paid and self.due < today
PY
cat > invoicer/store.py <<'PY'
import json
from datetime import date
from decimal import Decimal
from pathlib import Path

from invoicer.invoice import Invoice, Line


def load(path: Path) -> list[Invoice]:
    invoices = []
    for raw in json.loads(path.read_text()):
        lines = [Line(l["description"], l["quantity"], Decimal(l["unit_price"])) for l in raw["lines"]]
        invoices.append(
            Invoice(
                number=raw["number"],
                customer=raw["customer"],
                due=date.fromisoformat(raw["due"]),
                lines=lines,
                discount=Decimal(raw.get("discount", "0")),
                paid=raw.get("paid", False),
            )
        )
    return invoices
PY
cat > invoicer/cli.py <<'PY'
import argparse
from datetime import date
from pathlib import Path

from invoicer.store import load


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="invoicer")
    commands = parser.add_subparsers(dest="command", required=True)
    listing = commands.add_parser("list", help="list invoices")
    listing.add_argument("--file", type=Path, default=Path("invoices.json"))
    listing.add_argument("--unpaid", action="store_true", help="only invoices not paid yet")
    args = parser.parse_args(argv)

    invoices = load(args.file)
    if args.unpaid:
        invoices = [invoice for invoice in invoices if not invoice.paid]
    today = date.today()
    for invoice in invoices:
        mark = "OVERDUE" if invoice.is_overdue(today) else ""
        print(f"{invoice.number}  {invoice.customer:<20} {invoice.total():>10}  {invoice.due}  {mark}")
    return 0
PY
cat > invoicer/__main__.py <<'PY'
import sys

from invoicer.cli import main

sys.exit(main())
PY
touch tests/__init__.py
cat > tests/test_invoice.py <<'PY'
import unittest
from datetime import date
from decimal import Decimal

from invoicer.invoice import Invoice, Line


def invoice(*lines: Line, discount: str = "0") -> Invoice:
    return Invoice("INV-1", "Acme", date(2026, 12, 1), list(lines), Decimal(discount))


class TotalTest(unittest.TestCase):
    def test_total_adds_tax(self):
        self.assertEqual(invoice(Line("Hosting", 1, Decimal("100.00"))).total(), Decimal("120.00"))

    def test_total_applies_discount_before_tax(self):
        bill = invoice(Line("Support", 2, Decimal("50.00")), discount="0.10")
        self.assertEqual(bill.total(), Decimal("108.00"))

    def test_total_rounds_half_up(self):
        bill = invoice(Line("Domain", 1, Decimal("0.8375")))
        self.assertEqual(bill.total(), Decimal("1.01"))

    def test_total_rounds_half_cent_of_many_lines(self):
        bill = invoice(*(Line("Seat", 1, Decimal("0.6875")) for _ in range(3)))
        self.assertEqual(bill.total(), Decimal("2.48"))


class OverdueTest(unittest.TestCase):
    def test_unpaid_after_due_date_is_overdue(self):
        self.assertTrue(invoice().is_overdue(date(2026, 12, 2)))

    def test_paid_is_never_overdue(self):
        bill = invoice()
        bill.paid = True
        self.assertFalse(bill.is_overdue(date(2027, 1, 1)))


if __name__ == "__main__":
    unittest.main()
PY
cat > invoices.json <<'JSON'
[
  {"number": "INV-1041", "customer": "Northwind Traders", "due": "2026-11-20",
   "lines": [{"description": "Hosting", "quantity": 12, "unit_price": "19.99"}]},
  {"number": "INV-1042", "customer": "Blue Harbor Cafe", "due": "2026-12-15", "discount": "0.10",
   "lines": [{"description": "Support hours", "quantity": 6, "unit_price": "45.00"}]},
  {"number": "INV-1043", "customer": "Lumen Studio", "due": "2026-10-31", "paid": true,
   "lines": [{"description": "Design review", "quantity": 1, "unit_price": "640.00"}]},
  {"number": "INV-1047", "customer": "Alder & Finch", "due": "2026-12-02",
   "lines": [{"description": "Support hours", "quantity": 9, "unit_price": "45.00"}]},
  {"number": "INV-1048", "customer": "Marlow Press", "due": "2026-12-08",
   "lines": [{"description": "Design review", "quantity": 2, "unit_price": "320.00"}]},
  {"number": "INV-1049", "customer": "Kestrel Labs", "due": "2026-12-11",
   "lines": [{"description": "Hosting", "quantity": 3, "unit_price": "19.99"}]},
  {"number": "INV-1050", "customer": "Orchard Dental", "due": "2026-12-18",
   "lines": [{"description": "Onboarding", "quantity": 4, "unit_price": "75.00"}]},
  {"number": "INV-1051", "customer": "Saltmarsh Inn", "due": "2026-12-22",
   "lines": [{"description": "Domain renewal", "quantity": 5, "unit_price": "14.50"}]},
  {"number": "INV-1044", "customer": "Ferry & Sons", "due": "2027-11-30",
   "lines": [{"description": "Domain renewal", "quantity": 3, "unit_price": "14.50"}]},
  {"number": "INV-1045", "customer": "Juniper Clinic", "due": "2027-12-15", "paid": true,
   "lines": [{"description": "Onboarding", "quantity": 8, "unit_price": "75.00"}]},
  {"number": "INV-1046", "customer": "Copperfield Bakery", "due": "2027-12-31",
   "lines": [{"description": "Hosting", "quantity": 12, "unit_price": "19.99"}]}
]
JSON
cat > invoicer/web.py <<'PY'
"""The invoices as a web page: `python3 -m invoicer.web --port 8000`."""

import argparse
from datetime import date
from html import escape
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

from invoicer.store import load

STYLE = Path(__file__).parent / "static" / "style.css"
FILTERS = [("all", "All"), ("unpaid", "Unpaid"), ("overdue", "Overdue")]


def status(invoice, today: date) -> str:
    if invoice.paid:
        return "paid"
    return "overdue" if invoice.is_overdue(today) else "open"


def render(invoices, show: str) -> str:
    today = date.today()
    shown = [i for i in invoices if show == "all"
             or (show == "unpaid" and not i.paid)
             or (show == "overdue" and i.is_overdue(today))]
    outstanding = sum(i.total() for i in invoices if not i.paid)
    overdue = sum(1 for i in invoices if i.is_overdue(today))
    tabs = "".join(
        f'<a href="?show={key}"{" aria-current=page" if key == show else ""}>{name}</a>'
        for key, name in FILTERS)
    rows = "".join(
        f'<tr class="{status(i, today)}"><td>{i.number}</td><td>{escape(i.customer)}</td>'
        f'<td>{i.due:%d %b %Y}</td><td class="money">{i.total():,}</td>'
        f'<td><span class="badge {status(i, today)}">{status(i, today).title()}</span></td></tr>'
        for i in shown)
    return f"""<!doctype html>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Invoicer</title>
<link rel="stylesheet" href="/style.css">
<main>
  <header><h1>Invoicer</h1><nav>{tabs}</nav></header>
  <section class="stats">
    <div><span>Outstanding</span><strong>{outstanding:,}</strong></div>
    <div><span>Overdue</span><strong>{overdue}</strong></div>
    <div><span>Invoices</span><strong>{len(invoices)}</strong></div>
  </section>
  <table>
    <thead><tr><th>Number</th><th>Customer</th><th>Due</th><th class="money">Total</th><th>Status</th></tr></thead>
    <tbody>{rows}</tbody>
  </table>
</main>
"""


class Page(BaseHTTPRequestHandler):
    invoices = Path("invoices.json")

    def do_GET(self) -> None:
        url = urlparse(self.path)
        if url.path == "/style.css":
            self.reply("text/css", STYLE.read_text())
        elif url.path == "/":
            show = parse_qs(url.query).get("show", ["all"])[0]
            self.reply("text/html", render(load(self.invoices), show))
        else:
            self.send_error(404)

    def reply(self, kind: str, body: str) -> None:
        data = body.encode()
        self.send_response(200)
        self.send_header("Content-Type", f"{kind}; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(data)


def main() -> None:
    parser = argparse.ArgumentParser(prog="invoicer.web")
    parser.add_argument("--port", type=int, default=8000)
    port = parser.parse_args().port
    print(f"Serving invoices on http://localhost:{port}", flush=True)
    ThreadingHTTPServer(("127.0.0.1", port), Page).serve_forever()


if __name__ == "__main__":
    main()
PY
mkdir -p invoicer/static
cat > invoicer/static/style.css <<'CSS'
:root {
  color-scheme: light;
  font-family: Inter, system-ui, sans-serif;
  color: #1c2430;
  background: #f5f6f8;
}
body { margin: 0; }
main {
  max-width: 46rem;
  margin: 0 auto;
  padding: 1.5rem 1rem;
}
header {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
}
h1 { margin: 0; font-size: 1.5rem; }
nav {
  display: flex;
  gap: 0.25rem;
  padding: 0.25rem;
  border-radius: 0.6rem;
  background: #e7e9ee;
}
nav a {
  padding: 0.35rem 0.8rem;
  border-radius: 0.4rem;
  color: #4a5568;
  text-decoration: none;
}
nav a[aria-current] { background: #fff; color: #1c2430; }
.stats {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 0.75rem;
  margin: 1.25rem 0;
}
.stats div, table {
  border: 1px solid #e3e6ec;
  border-radius: 0.75rem;
  background: #fff;
}
.stats div { padding: 0.8rem 1rem; }
.stats span { display: block; color: #6b7585; }
.stats strong { font-size: 1.5rem; }
table {
  width: 100%;
  border-collapse: collapse;
  overflow: hidden;
  font-size: 0.875rem;
}
th, td {
  padding: 0.8rem 0.5rem;
  border-bottom: 1px solid #eef0f3;
  text-align: left;
  white-space: nowrap;
}
th { color: #6b7585; font-size: 0.75rem; }
.money {
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.badge {
  padding: 0.15rem 0.55rem;
  border-radius: 1rem;
  font-size: 0.75rem;
  font-weight: 600;
}
.badge.paid { background: #e3f4ea; color: #1d7a45; }
.badge.open { background: #eaeefb; color: #3b4fa8; }
.badge.overdue {
  background: #fdeceb;
  color: #b3372f;
}
CSS
cat > watch.py <<'PY'
"""Runs the tests again whenever a source file changes: `python3 watch.py`."""

import re
import subprocess
import sys
import time
from pathlib import Path

WATCHED = ["invoicer", "tests"]


def stamp() -> float:
    return max(path.stat().st_mtime for folder in WATCHED for path in Path(folder).rglob("*.py"))


def run() -> None:
    print("\n\x1b[1m$ python3 -m unittest discover -v\x1b[0m", flush=True)
    tests = subprocess.run([sys.executable, "-B", "-m", "unittest", "discover", "-v"],
                           capture_output=True, text=True)
    for line in tests.stderr.splitlines():
        line = re.sub(r" \(tests\.[^)]*\)", "", line)
        if line.endswith("... ok"):
            line = line.replace("... ok", "... \x1b[32mok\x1b[0m")
        elif line.endswith("... FAIL") or line.startswith(("FAIL", "AssertionError")):
            line = f"\x1b[31m{line}\x1b[0m"
        elif line == "OK":
            line = "\x1b[1;32mOK\x1b[0m"
        # unittest's rules are wider than the side panel and would wrap.
        print(line[:60] if line[:3] in ("===", "---") else line)
    print("\x1b[2mwatching invoicer/ and tests/ for changes\x1b[0m", flush=True)


seen = 0.0
while True:
    if stamp() != seen:
        seen = stamp()
        run()
    time.sleep(0.5)
PY
cat > CLAUDE.md <<'MD'
# invoicer

- Amounts are `Decimal` from the moment they are read until they are printed.
- Tests: `python3 -m unittest discover -v`.
MD
mkdir -p .claude/skills/money-math
cat > .claude/skills/money-math/SKILL.md <<'MD'
---
name: money-math
description: Rules for amounts in invoicer: Decimal only, cents half up, tax after discount.
---

Round to cents with `cents()` in `invoicer/money.py`: half up, as invoices do.
MD
printf '__pycache__/\n*.pyc\n' > .gitignore
git init -q -b main
git config user.name "Sam Rivera"
git config user.email "sam@example.com"
git add -A
git commit -qm "Invoices, totals and the list command"
