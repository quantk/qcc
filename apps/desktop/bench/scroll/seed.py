"""Fills a daemon's data directory with synthetic threads shaped like real ones.

    python3 seed.py DIR      DIR/repo, DIR/data (needs `qccd` on PATH)

The journal is written straight into the database the daemon made, and the projections are left
for the daemon to fold again on its next start.
"""
import json, os, pathlib, random, signal, sqlite3, struct, subprocess, sys, time, uuid, zlib

root = pathlib.Path(sys.argv[1]).resolve()
repo, data = root / "repo", root / "data"
root.mkdir(parents=True, exist_ok=True)
subprocess.run([sys.executable, str(pathlib.Path(__file__).parent.parent / "make-repo.py"), str(repo)], check=True)

(repo / "guide.md").write_text((pathlib.Path(__file__).parent / "reply.md").read_text() * 2)

data.mkdir()
env = {k: v for k, v in os.environ.items() if k != "QCC_THREAD_ID"} | {"QCC_DATA_DIR": str(data), "QCC_SOCKET": str(root / "d.sock")}
daemon = subprocess.Popen(["qccd"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
while not (root / "d.sock").exists():
    time.sleep(0.05)
time.sleep(0.5)
daemon.send_signal(signal.SIGTERM)
daemon.wait()

r = random.Random(11)
now = int(time.time() * 1000)
WORDS = ("the daemon keeps every thread in a journal and folds it into a projection so that the window can show "
         "what an agent does without reading the whole timeline again when lines arrive while прокрутка ленты "
         "должна оставаться плавной даже если ответ длинный и содержит таблицы списки и блоки кода").split()


def words(low, high):
    return " ".join(r.choice(WORDS) for _ in range(r.randint(low, high)))


def path():
    return f"src/mod{r.randrange(20)}/file{r.randrange(20)}.{r.choice(['ts', 'rs', 'py'])}"


def code(language, lines):
    out = []
    for i in range(lines):
        out.append({
            "ts": f"  const value{i} = await store.read<{r.choice(['Thread', 'Entry'])}>(\"key-{r.randrange(999)}\", {{ limit: {r.randrange(99)} }});",
            "rust": f"    let value_{i} = self.store.read(&key, {r.randrange(99)}).map_err(|error| Failure::from(error))?; // {words(2, 5)}",
            "python": f"    result_{i} = [item.name for item in values if item.count > {r.randrange(99)} and item.kind == \"x\"]",
            "bash": f"grep -rn \"value{r.randrange(99)}\" src/ | head -{r.randrange(50)}",
        }[language])
    return f"```{language}\n" + "\n".join(out) + "\n```"


def paragraph():
    parts = [words(15, 45)]
    if r.random() < 0.6:
        parts.append(f"see `{path()}:{r.randrange(1, 200)}` and **{words(2, 4)}**")
    if r.random() < 0.3:
        parts.append(f"[{words(1, 3)}](https://example.com/{r.randrange(999)}), `{r.choice(WORDS)}()`")
    return ", ".join(parts).capitalize() + "."


def table():
    rows = [f"| `{path()}` | {words(3, 9)} | {r.randrange(1000)} | {words(1, 3)} |" for _ in range(r.randint(4, 14))]
    return "| File | What | Count | State |\n| --- | --- | ---: | --- |\n" + "\n".join(rows)


def reply(size):
    blocks = [paragraph()]
    for _ in range(size):
        blocks.append(r.choice([
            paragraph,
            paragraph,
            lambda: f"## {words(2, 6).capitalize()}\n\n{paragraph()}",
            lambda: "\n".join(f"- {words(5, 18)} `{path()}`" for _ in range(r.randint(3, 8))),
            lambda: "\n".join(f"{i + 1}. **{words(1, 3)}** {words(6, 20)}" for i in range(r.randint(3, 6))),
            table,
            lambda: code(r.choice(["ts", "rust", "python", "bash"]), r.randint(4, 40)),
        ])())
    return "\n\n".join(blocks)


def diff(name, hunks, size):
    out, line = [f"--- a/{name}", f"+++ b/{name}"], 1
    for _ in range(hunks):
        body = []
        for i in range(size):
            text = f"const value{i} = compute({r.randrange(999)}, \"{r.choice(WORDS)}\");"
            kind = r.choice("  +-")
            body.append(kind + text)
        old, new = sum(b[0] != "+" for b in body), sum(b[0] != "-" for b in body)
        out += [f"@@ -{line},{old} +{line},{new} @@"] + body
        line += 200
    return "\n".join(out) + "\n"


TOOLS = ["WebFetch"] + [f"mcp__{server}__{verb}_{what}" for server in ("docs", "tracker") for verb in ("read", "write", "find") for what in ("page", "issue", "file", "comment")]
db = sqlite3.connect(data / "qcc.db")


def ident(kind):
    return f"{kind}_{uuid.UUID(int=r.getrandbits(128)).hex}"


class Thread:
    def __init__(self, title, at, cwd=repo, **more):
        self.id, self.seq, self.at, self.events = ident("thr"), 0, at, []
        self.tokens = {"input_tokens": 0, "output_tokens": 0}
        self.data = {"id": self.id, "provider": "echo", "cwd": str(cwd), "title": title, "status": "idle", "created_at": at, "updated_at": at, "last_seq": 0, **more}
        self.say("thread/created", thread=self.data)

    def say(self, kind, **payload):
        self.seq += 1
        self.at += r.randint(200, 4000)
        self.events.append((self.id, self.seq, self.at, json.dumps({"type": kind, **payload}, ensure_ascii=False)))

    def item(self, turn, **shape):
        self.say("item/completed", turn_id=turn, item={"id": ident("item"), "status": "completed", **shape})

    def turn(self, steps, size):
        turn = ident("turn")
        self.say("input/submitted", text=words(6, 60).capitalize() + "?")
        self.say("turn/started", turn_id=turn)
        for _ in range(steps):
            for _ in range(r.randint(1, 5)):
                choice = r.random()
                if choice < 0.35:
                    self.item(turn, type="command", command=f"cargo test -p {r.choice(WORDS)} -- --nocapture | tail -{r.randrange(90)}",
                              output="\n".join(f"test {words(2, 6).replace(' ', '::')} ... ok" for _ in range(r.randint(2, 60))), exit_code=0)
                elif choice < 0.6:
                    self.item(turn, type="fileRead", path=str(repo / path()), start_line=r.randrange(1, 100), line_count=50)
                elif choice < 0.7:
                    self.item(turn, type="search", query=words(1, 3))
                elif choice < 0.85:
                    self.item(turn, type="reasoning", text=words(30, 120))
                else:
                    self.item(turn, type="tool", name=r.choice(TOOLS), input={"url": "https://example.com", "prompt": words(5, 10)}, output=words(40, 200))
            if r.random() < 0.6:
                name = path()
                self.item(turn, type="fileChange", path=str(repo / name), diff=diff(name, r.randint(1, 3), r.randint(4, 14)))
            if r.random() < 0.5:
                self.item(turn, type="agentMessage", text=paragraph())
        self.item(turn, type="agentMessage", text=reply(size))
        self.tokens["input_tokens"] += r.randrange(200_000)
        self.tokens["output_tokens"] += r.randrange(9_000)
        self.say("usage/updated", usage={"total": self.tokens, "last": self.tokens})
        self.say("turn/completed", turn_id=turn, status="completed", point="1")

    def save(self):
        self.data["last_seq"] = self.seq
        db.execute("INSERT INTO threads VALUES (?, ?, ?)", (self.id, self.data["created_at"], json.dumps(self.data)))
        db.executemany("INSERT INTO events VALUES (?, ?, ?, ?)", self.events)


for index in range(14):
    (root / f"project-{index}").mkdir()
for index in range(400):
    thread = Thread(f"{words(3, 9).capitalize()} {index}", now - (index + 10) * 3_600_000, root / f"project-{index % 14}")
    thread.turn(1, 1)
    thread.save()
long = Thread("BENCH long thread", now - 20_000_000)
for _ in range(300):
    long.turn(r.randint(1, 5), r.randint(2, 14))
long.save()
stream = Thread("BENCH streaming thread", now - 19_000_000)
for _ in range(60):
    stream.turn(r.randint(1, 5), r.randint(2, 14))
stream.save()
def picture(name, width, height):
    """A PNG that does not compress to nothing: a gradient with noise, as heavy to decode as a screenshot."""
    noise = r.randbytes(4096)
    rows = b"".join(
        b"\0" + bytes((x * 255 // width if c == 0 else y * 255 // height if c == 1 else noise[(x * 7 + y) % 4096]) for x in range(0, width, 4) for c in range(3)) for y in range(0, height, 4)
    )
    chunk = lambda kind, body: struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    file = root / "pictures" / name
    file.parent.mkdir(exist_ok=True)
    file.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width // 4, height // 4, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows, 1)) + chunk(b"IEND", b""))
    return file


PICTURES = [picture(f"shot-{i}.png", 4 * w, 4 * h) for i, (w, h) in enumerate([(2560, 1440), (1200, 1600), (1920, 1080), (900, 500)] * 2)]


def fenced(language, body):
    return f"```{language}\n{body}\n```"


def chart():
    n = r.randint(8, 60)
    return fenced("chart", json.dumps({"type": r.choice(["line", "bar", "area", "scatter"]), "title": words(2, 5), "x": {"values": list(range(n))},
                                       "series": [{"name": f"s{k}", "values": [r.randrange(1000) for _ in range(n)]} for k in range(r.randint(1, 4))]}))


def mermaid():
    n = r.randint(6, 18)
    return fenced("mermaid", "flowchart TD\n" + "\n".join(f"  n{i}[{r.choice(WORDS)} {i}] --> n{r.randrange(i + 1, n + 1)}[{r.choice(WORDS)}]" for i in range(n)))


def page():
    return fenced("html", "<!doctype html><style>body{font:14px sans-serif;background:linear-gradient(#eef,#fee)}</style>" + "".join(f"<p>{words(5, 20)}</p>" for _ in range(8)))


def wide():
    columns = 16
    line = lambda cells: "| " + " | ".join(cells) + " |"
    return "\n".join([line(f"column {i}" for i in range(columns)), line("---" for _ in range(columns))] + [line(words(1, 4) for _ in range(columns)) for _ in range(30)])


def one_line():
    return fenced("ts", "\n".join(f"const data{i} = [" + ", ".join(str(r.randrange(10**6)) for _ in range(r.choice([20, 400, 2500]))) + "];" for i in range(12)))


# A thread for each kind of content the long one has none of.
def replies(title, block):
    thread = Thread(title, now - 18_000_000)
    for _ in range(40):
        turn = ident("turn")
        thread.say("input/submitted", text=words(6, 30))
        thread.say("turn/started", turn_id=turn)
        thread.item(turn, type="agentMessage", text="\n\n".join([paragraph(), block(), paragraph()]))
        thread.say("turn/completed", turn_id=turn, status="completed", point="1")
    thread.save()


for title, block in [("KIND charts", chart), ("KIND mermaid", mermaid), ("KIND html", page), ("KIND tables", wide), ("KIND lines", one_line), ("KIND notes", paragraph),
                     ("KIND pictures", lambda: f"![shot]({r.choice(PICTURES)})")]:
    replies(title, block)

attached = Thread("KIND attachments", now - 18_000_000)
for _ in range(40):
    turn = ident("turn")
    files = r.sample(PICTURES, 3)
    attached.say("input/submitted", text=words(6, 30), attachments=[{"name": f.name, "mime": "image/png", "path": str(f), "size": f.stat().st_size} for f in files])
    attached.say("turn/started", turn_id=turn)
    attached.item(turn, type="fileRead", path=str(files[0]))
    attached.item(turn, type="agentMessage", text=paragraph())
    attached.say("turn/completed", turn_id=turn, status="completed", point="1")
attached.save()

steps = Thread("KIND steps", now - 18_000_000)
for _ in range(80):
    steps.turn(r.randint(4, 12), 0)
steps.save()

parent = Thread("KIND subthreads", now - 18_000_000)
for _ in range(30):
    turn, children = ident("turn"), []
    parent.say("input/submitted", text=words(6, 30))
    parent.say("turn/started", turn_id=turn)
    for _ in range(3):
        child = Thread(words(3, 6), now - 17_000_000, parent=parent.id)
        child.turn(1, 0)
        child.save()
        children.append(child.id)
        parent.item(turn, type="command", command=f"qcc thread spawn --prompt '{words(4, 9)}'", output=child.id, exit_code=0)
    parent.item(turn, type="agentMessage", text=paragraph())
    parent.say("turn/completed", turn_id=turn, status="completed", point="1")
    parent.say("input/submitted", text=words(20, 60), origin={"kind": "children_finished", "threads": children})
parent.save()

replies("KIND running", paragraph)
db.execute("DELETE FROM meta WHERE key = 'projection'")
db.commit()
