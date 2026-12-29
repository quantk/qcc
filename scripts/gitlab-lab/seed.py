"""Fills an empty GitLab: people, repositories with a history, and merge requests, each for
a case of its own. The commits are the patches in `repos/`, so their hashes are always the same.
"""

from __future__ import annotations

import datetime
import json
import re
import secrets
import tempfile
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path

import access
import server
from gitlab import Gitlab, git, of_request, quoted, wait_for, wait_for_head
from state import Person, Problem, State, say

REPOS = Path(__file__).parent / "repos"
GROUP = "harbor"
REVIEWER = "reviewer"
MAINTAINER = "mara"
# Developers push branches, comment and approve; only the maintainer merges. Priya is in no
# project and works from a fork.
PEOPLE = {
    REVIEWER: ("Robin Hale", 30),
    MAINTAINER: ("Mara Lindqvist", 40),
    "tomas": ("Tomas Reyes", 30),
    "ivan": ("Ivan Petrenko", 30),
    "priya": ("Priya Nair", None),
}


@dataclass
class Request:
    author: str
    title: str
    description: str
    # The commit of the target its branch starts from.
    start: str = "main"
    reviewers: list[str] = field(default_factory=lambda: [REVIEWER])
    checks: str | None = None
    fork: bool = False


@dataclass
class Repository:
    description: str
    visibility: str
    # By the name of the branch, in the order they are opened.
    requests: dict[str, Request]


REPOSITORIES = {
    "tidebook": Repository(
        "Berth bookings for a small marina",
        "public",
        {
            "occupancy-total": Request(
                "ivan",
                "A total under the occupancy report",
                "The office added the rows up by hand every month.",
                checks="success",
            ),
            "waiting-list": Request(
                "ivan",
                "Лист ожидания для занятых причалов",
                """Когда на нужные даты всё занято, лодку можно поставить в лист ожидания. Если бронь отменяют, \
причал получает первая лодка из листа, которая на нём помещается.

- `Harbour.wait` ставит в лист; если есть свободный причал, отказывает и называет его.
- Отмена брони и передача причала идут в одной транзакции.
- Цена считается по тарифу на день передачи.

В командную строку пока не выведено: сначала хочу договориться о правилах.""",
                checks="success",
            ),
            "long-stays-and-refunds": Request(
                "tomas",
                "Discounts for long stays, refunds for cancelled ones",
                """Two things the office asked for before the season:

- a stay of 7 nights or more is 10% cheaper, one of 28 nights or more 25%;
- `tidebook refund ID` pays a cancelled booking back: all of it two weeks before arrival, half three days \
before, nothing later. Refunds are kept in a table of their own, so that the books add up.

`tidebook find NAME` comes along with it: people call and give the name of the boat, not a number.

Covered by tests.""",
                checks="success",
            ),
            "name-the-dates": Request(
                "mara",
                "Name the dates when a booking is refused",
                """"Berth A1 is taken by Sea Otter" made the office open the list to see until when. The message says it \
now, and a stay that ends before it begins shows both dates, which are usually swapped.""",
                checks="success",
            ),
            "csv-export": Request(
                "priya",
                "Export bookings as CSV",
                """Our sailing club keeps its accounts in a spreadsheet. `tidebook export > bookings.csv` writes every booking \
with the same amounts `list` shows.

First contribution here, tell me if I missed a rule.""",
                checks="success",
                fork=True,
            ),
        },
    ),
    "quartermaster": Repository(
        "The stockroom of the harbour workshop",
        "public",
        {
            "uuid-ids": Request(
                "tomas",
                "Random ids for everything",
                "Counting up breaks when two copies of the stockroom are merged. UUIDs do not.",
                start="main~1",
            ),
            "safety-stock": Request(
                "tomas",
                "Keep a safety stock for late deliveries",
                """Twice this autumn a delivery came three days late and the shelf was empty. Every item gets a `safetyStock`: \
pieces that are ordered on top and count towards the limit.

Items saved before have none, which is what they do today.""",
                start="main~1",
                checks="success",
            ),
            "whole-packs": Request(
                REVIEWER,
                "Refuse a delivery that is not whole packs",
                """Somebody received 5 packs as "5" and the stock was off by 245 bolts. What we get comes in whole packs, so \
anything else is a mistake worth asking about at the counter.""",
                start="main~1",
                reviewers=["mara", "tomas"],
                checks="success",
            ),
            "feature-folders": Request(
                "mara",
                "One folder per feature, a generated client, no legacy export",
                """Adding a field to an item touched five folders. Now `src/features/items/` has all of it.

Best read commit by commit:

1. **Moves only.** `git show --stat -M` has nothing but renames and imports.
2. The export to the old warehouse program goes: it was turned off on 1 December.
3. `openapi.json` and the client for the web page made from it (`npm run generate`), with a test that runs it \
against the real server.
4. A map of the racks for the README, and `AGENTS.md` says where things are now.

No behaviour changes except for `/legacy/stock.xml`, which is a 404.""",
                checks="running",
            ),
            "shelf-labels": Request(
                "ivan",
                "Draft: Print labels for shelves",
                """Not ready: long names run off the label, and nothing prints it yet. Up early for the barcode format, \
comments on that are welcome.

- [x] ZPL for a 50 × 25 mm label
- [ ] cut long names
- [ ] `POST /items/:id/label`""",
                start="main~1",
                reviewers=[],
            ),
        },
    ),
    "gangway": Repository(
        "Takes signed events from partners and delivers them inside",
        "private",
        {
            "backoff": Request(
                "mara",
                "Wait longer after every failed delivery",
                """When a service was down for ten minutes, we knocked every 5 seconds and gave the events up after half a minute. The \
delay doubles now, so an event survives about 10 minutes of silence.

Some of the delay is random, or everything that failed together comes back together.""",
                checks="failed",
            ),
            "constant-time": Request(
                "tomas",
                "Сравнивать подписи за постоянное время",
                """`==` останавливается на первом несовпавшем символе, и по времени ответа подпись можно подобрать по частям. \
`hmac.Equal` смотрит на все символы.

Поведение не меняется, тесты те же.""",
                checks="success",
            ),
        },
    ),
}

DEFAULTS = {
    "signup_enabled": False,
    "gravatar_enabled": False,
    "usage_ping_enabled": False,
    "version_check_enabled": False,
    "gitlab_product_usage_data_enabled": False,
    "hide_third_party_offers": True,
    "whats_new_variant": "disabled",
    "can_create_group": False,
    "import_sources": [],
}

# Said of every project: for a while after a start GitLab goes on by the setting it had. The
# jobs of Auto DevOps would wait for a runner for ever and hide the checks reported here.
NO_JOBS = {"auto_devops_enabled": False}

# The one thing the API cannot do for itself. The values come with the script over stdin.
FIRST_TOKEN = """
given = JSON.parse(%s)
root = User.find_by_username!("root")
root.update!(password: given["password"], password_confirmation: given["password"])
token = root.personal_access_tokens.build(name: "lab seeding", scopes: ["api"], expires_at: 2.days.from_now)
token.set_token(given["token"])
token.save!
"""


def _password() -> str:
    return secrets.token_urlsafe(18)


def build(name: str, folder: Path) -> None:
    """The repository from its patches, with every branch where it starts."""
    folder.mkdir()
    git(folder, "init", "--quiet", "--initial-branch", "main")
    _apply(folder, name, "main")
    for branch, request in REPOSITORIES[name].requests.items():
        git(folder, "checkout", "--quiet", "-b", branch, request.start)
        _apply(folder, name, branch)
    git(folder, "checkout", "--quiet", "main")


def _apply(folder: Path, name: str, patches: str) -> None:
    for patch in sorted((REPOS / name / patches).glob("*.patch")):
        sender = re.search(r"^From: (.*) <(.*)>$", patch.read_text(), re.MULTILINE)
        committer = {"GIT_COMMITTER_NAME": sender[1], "GIT_COMMITTER_EMAIL": sender[2]}
        flags = ("--quiet", "--keep-cr", "--committer-date-is-author-date")
        git(folder, "am", *flags, str(patch), env=committer)


class Seeding:
    def __init__(self, state: State, folder: Path) -> None:
        self.state = state
        self.folder = folder
        self.root = Gitlab(state.url, "root", "")
        self.people: dict[str, Gitlab] = {}

    def admin(self) -> None:
        self.state.root_password = _password()
        token = f"glpat-{secrets.token_hex(20)}"
        given = json.dumps({"password": self.state.root_password, "token": token})
        # A JSON string is a Ruby one too, but for the interpolation it would allow.
        server.rails(FIRST_TOKEN % json.dumps(given).replace("#", "\\u0023"))
        self.root = Gitlab(self.state.url, "root", token)
        self.root.put("application/settings", **DEFAULTS)

    def join(self) -> None:
        group = self.root.post("groups", name="Harbor", path=GROUP, visibility="public")
        until = (datetime.date.today() + datetime.timedelta(days=360)).isoformat()

        def one(username: str, name: str, level: int | None) -> tuple[str, Person]:
            password = _password()
            user = self.root.post(
                "users", username=username, name=name, email=f"{username}@lab.invalid",
                password=password, skip_confirmation=True,
            )  # fmt: skip
            # `api` is the least that writes: comments, statuses and, for authors, commits.
            token = self.root.post(
                f"users/{user['id']}/personal_access_tokens",
                name="gitlab-lab", scopes=["api"], expires_at=until,
            )["token"]  # fmt: skip
            if level is not None:
                self.root.post(f"groups/{group['id']}/members", user_id=user["id"], access_level=level)
            return username, Person(user["id"], password, token)

        for username, (name, level) in PEOPLE.items():
            _, person = one(username, name, level)
            self.state.people[username] = person
            self.people[username] = Gitlab(self.state.url, username, person.token)
        self.people[REVIEWER].post("user/keys", title="gitlab-lab", key=access.new_key())
        self.group_id = group["id"]

    def repository(self, name: str) -> None:
        what = REPOSITORIES[name]
        project = f"{GROUP}/{name}"
        folder = self.folder / name
        build(name, folder)
        self.root.post(
            "projects", name=name, path=name, namespace_id=self.group_id, visibility=what.visibility,
            description=what.description, default_branch="main", **NO_JOBS,
        )  # fmt: skip
        maintainer = self.people[MAINTAINER]
        maintainer.push(folder, project, "main")
        wait_for(
            f"{project} to have its main branch",
            lambda: maintainer.get(f"projects/{quoted(project)}/repository/branches") or None,
        )
        for branch, request in what.requests.items():
            if not request.fork:
                self.state.requests[branch] = (project, self.open(name, branch, request))
        TALKS[name](self)
        # The first fork moves the objects of its project into a pool, and for as long as
        # GitLab goes on reading the project it does not find some of them. So it comes last.
        for branch, request in what.requests.items():
            if request.fork:
                self.state.requests[branch] = (project, self.open(name, branch, request))

    def open(self, name: str, branch: str, what: Request) -> int:
        project, folder = f"{GROUP}/{name}", self.folder / name
        author = self.people[what.author]
        source = self.fork(project, author) if what.fork else project
        author.push(folder, source, branch)
        fields = {
            "source_branch": branch, "target_branch": "main", "title": what.title,
            "description": what.description, "remove_source_branch": False,
        }  # fmt: skip
        reviewers = [self.state.people[person].id for person in what.reviewers]
        if what.fork:
            fields["target_project_id"] = author.get(f"projects/{quoted(project)}")["id"]
        else:
            fields["reviewer_ids"] = reviewers

        def create() -> int | None:
            try:
                return author.post(f"projects/{quoted(source)}/merge_requests", **fields)["iid"]
            except Problem as problem:
                # GitLab remembers what branches there were until it has worked through the push.
                if "does not exist" in str(problem):
                    return None
                raise

        iid = wait_for(f"{source} to have the branch {branch}", create)
        head = git(folder, "rev-parse", branch).strip()
        wait_for_head(author, project, iid, head)
        if what.fork:
            # Who is not in the project cannot ask for a review.
            self.people[MAINTAINER].put(of_request(project, iid), reviewer_ids=reviewers)
        if what.checks:
            checks(author, source, branch, head, what.checks)
        return iid

    def fork(self, project: str, author: Gitlab) -> str:
        fork = author.post(f"projects/{quoted(project)}/fork")["path_with_namespace"]
        wait_for(
            f"the fork {fork}",
            lambda: author.get(f"projects/{quoted(fork)}")["import_status"] == "finished" or None,
        )
        author.put(f"projects/{quoted(fork)}", **NO_JOBS)
        return fork

    # What was said in the merge requests.

    def on_line(self, who: str, branch: str, path: str, line: str, text: str) -> str:
        """Begins a discussion on the added line that reads `line`; gives back its id."""
        project, iid = self.state.requests[branch]
        person = self.people[who]
        refs = person.get(of_request(project, iid))["diff_refs"]
        folder = self.folder / project.split("/")[1]
        lines = git(folder, "show", f"{refs['head_sha']}:{path}").splitlines()
        at = [number for number, read in enumerate(lines, 1) if read.strip() == line]
        position = {
            "position_type": "text", "old_path": path, "new_path": path, "new_line": at[0], **refs,
        }  # fmt: skip
        path = f"{of_request(project, iid)}/discussions"
        return person.post(path, body=text, position=position)["id"]

    def reply(self, who: str, branch: str, discussion: str, text: str) -> None:
        path = f"{of_request(*self.state.requests[branch])}/discussions/{discussion}/notes"
        self.people[who].post(path, body=text)

    def resolve(self, who: str, branch: str, discussion: str) -> None:
        path = f"{of_request(*self.state.requests[branch])}/discussions/{discussion}"
        self.people[who].put(path, resolved=True)

    def say(self, who: str, branch: str, text: str) -> None:
        self.people[who].post(f"{of_request(*self.state.requests[branch])}/notes", body=text)

    def approve(self, who: str, branch: str) -> None:
        self.people[who].post(f"{of_request(*self.state.requests[branch])}/approve")

    def talk_in_tidebook(self) -> None:
        self.approve(REVIEWER, "occupancy-total")
        merge(self.people[MAINTAINER], *self.state.requests["occupancy-total"])

        branch, service = "waiting-list", "tidebook/service.py"
        only_one = self.on_line(
            REVIEWER, branch, service, "def _next_for(self, freed: Booking) -> Wish | None:",
            "Если отменили неделю, а в листе две короткие стоянки, которые вместе в неё помещаются, причал получит "
            "только первая. Остальные ночи будут пустовать. Так задумано?",
        )  # fmt: skip
        self.on_line(
            REVIEWER, branch, service, "for berth in self._store.berths():",
            "Лодка длиннее всех причалов встанет в лист и не дождётся никогда. Здесь стоит отказать сразу.",
        )  # fmt: skip
        order = self.on_line(
            REVIEWER, branch, "tidebook/store.py", '"""The one who asked first is first."""',
            "Порядок по `id` держится на AUTOINCREMENT. Может, записать это в комментарии к таблице?",
        )  # fmt: skip
        self.say(REVIEWER, branch, "Идея хорошая, правила понятны. Есть пара вопросов по строкам.")
        self.reply("ivan", branch, only_one, "Не задумано, проглядел. Отдам причал всем, кто помещается.")
        self.reply("ivan", branch, order, "AUTOINCREMENT как раз это и обещает, оставлю как есть.")
        self.resolve("ivan", branch, order)
        folder = self.folder / "tidebook"
        git(folder, "checkout", "--quiet", branch)
        _apply(folder, "tidebook", "waiting-list-after-review")
        head = git(folder, "rev-parse", branch).strip()
        author = self.people["ivan"]
        author.push(folder, f"{GROUP}/tidebook", branch)
        wait_for_head(author, *self.state.requests[branch], head)
        checks(author, f"{GROUP}/tidebook", branch, head, "success")

    def talk_in_quartermaster(self) -> None:
        self.say(
            "ivan", "uuid-ids",
            "People read these ids to each other over the phone. When do we merge two stockrooms?",
        )  # fmt: skip
        self.say("tomas", "uuid-ids", "Never so far. Fair enough, closing.")
        self.people["tomas"].put(of_request(*self.state.requests["uuid-ids"]), state_event="close")

        branch, receiving = "whole-packs", "src/services/receiving.ts"
        opened = self.on_line(
            "mara", branch, receiving,
            "if (quantity % item.packSize !== 0) throw invalid("
            "`${itemId} comes in packs of ${item.packSize}, not ${quantity}`);",
            "What about a pack that came open, with three bolts missing? Today I would receive 47.",
        )  # fmt: skip
        self.reply(
            REVIEWER, branch, opened,
            "Receive the pack and count the shelf: then it is written down that three were missing.",
        )  # fmt: skip
        self.on_line(
            "tomas", branch, "test/services/receiving.test.ts",
            'test("a part of a pack is refused", () => {',
            "Could you add the case of an item that comes one by one? `packSize: 1` is most of our items.",
        )  # fmt: skip

    def talk_in_gangway(self) -> None:
        branch, deliver = "backoff", "internal/deliver/deliver.go"
        shift = self.on_line(
            REVIEWER, branch, deliver, "wait := firstDelay << (attempts - 1)",
            "With `attempts == 0` this shifts by -1 and panics. Can that happen?",
        )  # fmt: skip
        self.reply("mara", branch, shift, "No: `Step` counts the failure before it asks for the delay.")
        self.reply(REVIEWER, branch, shift, "Right, I missed the line above. Fine then.")
        self.resolve(REVIEWER, branch, shift)
        readme = self.on_line(
            "tomas", branch, "README.md",
            "After 8 failures the event is given up and its id is logged.",
            "Worth saying how long that is in all, so that partners know when to send again.",
        )  # fmt: skip
        self.reply("mara", branch, readme, "Between 10 and 13 minutes. I will add it.")
        self.on_line(
            REVIEWER, branch, deliver, "return wait + rand.N(wait/5)",
            "A fifth is little when a thousand events failed in the same second: they still come back within one "
            "second of each other after the first failure. Why not anywhere between half and the whole delay?",
        )  # fmt: skip
        self.say(REVIEWER, branch, "The checks are red: `go vet`, as far as I can see. One question left in the code.")

        self.approve(REVIEWER, "constant-time")


TALKS = {
    "tidebook": Seeding.talk_in_tidebook,
    "quartermaster": Seeding.talk_in_quartermaster,
    "gangway": Seeding.talk_in_gangway,
}


def checks(author: Gitlab, project: str, branch: str, head: str, state: str) -> None:
    """Reports checks the way an outside CI does. No runner is needed."""
    fates = {"success": ("success", "success"), "failed": ("success", "failed")}
    names = ("tests", "lint")
    for name, fate in zip(names, fates.get(state, (state, state)), strict=True):
        path = f"projects/{quoted(project)}/statuses/{head}"
        author.post(path, state=fate, name=name, ref=branch, description=f"{name}: {fate}")


def merge(maintainer: Gitlab, project: str, iid: int) -> None:
    def look() -> str | None:
        status = maintainer.get(of_request(project, iid))["detailed_merge_status"]
        return None if status in ("checking", "unchecked", "preparing", "approvals_syncing") else status

    status = wait_for(f"GitLab to look whether {project}!{iid} can be merged", look)
    if status != "mergeable":
        raise Problem(f"{project}!{iid} cannot be merged: {status.replace('_', ' ')}")
    maintainer.put(f"{of_request(project, iid)}/merge")


def settle(person: Gitlab, requests: dict[str, tuple[str, int]]) -> None:
    """Until GitLab knows of every merge request whether it conflicts and how its checks went."""
    for branch, (project, iid) in requests.items():
        checks = REPOSITORIES[project.removeprefix(f"{GROUP}/")].requests[branch].checks

        def look(place: str = of_request(project, iid), checks: str | None = checks) -> bool | None:
            request = person.get(f"{place}?with_merge_status_recheck=true")
            pending = request["merge_status"] in ("checking", "unchecked", "cannot_be_merged_recheck")
            if pending and request["state"] == "opened":
                return None
            return (request["head_pipeline"] or {}).get("status") == checks or None

        wait_for(f"{project}!{iid} to have been looked at and its checks to be: {checks}", look)


def seed(state: State) -> None:
    with tempfile.TemporaryDirectory(prefix="gitlab-lab-") as folder:
        seeding = Seeding(state, Path(folder))
        say("creating the people")
        seeding.admin()
        seeding.join()
        say("pushing the repositories and opening merge requests")
        with ThreadPoolExecutor(3) as at_once:
            list(at_once.map(seeding.repository, REPOSITORIES))
        settle(seeding.people[REVIEWER], state.requests)
        seeding.root.call("DELETE", "personal_access_tokens/self")
