"""Fills a daemon's data directory with synthetic threads shaped like real ones.

    python3 seed.py DIR      DIR/repo, DIR/data (needs `qccd` on PATH)

The journal is written straight into the database the daemon made, and the projections are left
for the daemon to fold again on its next start.
"""
import json, os, pathlib, random, signal, sqlite3, subprocess, sys, time, uuid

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
    def __init__(self, title, at, cwd=repo):
        self.id, self.seq, self.at, self.events = ident("thr"), 0, at, []
        self.tokens = {"input_tokens": 0, "output_tokens": 0}
        self.data = {"id": self.id, "provider": "echo", "cwd": str(cwd), "title": title, "status": "idle", "created_at": at, "updated_at": at, "last_seq": 0}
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
db.execute("DELETE FROM meta WHERE key = 'projection'")
db.commit()
