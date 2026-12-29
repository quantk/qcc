"""What authors do to their merge requests while somebody reviews them."""

from __future__ import annotations

import re
import tempfile
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path

import seed
from gitlab import Gitlab, git, of_request, quoted, wait_for_head
from state import Problem, State

COMMENT = {".py": "# ", ".go": "// ", ".ts": "// ", ".mjs": "// "}


def person(state: State, username: str) -> Gitlab:
    found = state.people.get(username)
    if found is None:
        raise Problem(f"nobody here is called {username}; there are {', '.join(state.people)}")
    return Gitlab(state.url, username, found.token)


class Request:
    """A merge request by its short name (`waiting-list`) or number (`tidebook!2`)."""

    def __init__(self, state: State, name: str) -> None:
        self.state = state
        if name in state.requests:
            self.project, self.iid = state.requests[name]
        elif match := re.fullmatch(r"(?:harbor/)?([\w-]+)!(\d+)", name):
            self.project, self.iid = f"{seed.GROUP}/{match[1]}", int(match[2])
        else:
            known = ", ".join(state.requests)
            raise Problem(f"there is no merge request {name}: give one of {known}, or tidebook!2")
        self.path = of_request(self.project, self.iid)
        self.maintainer = person(state, seed.MAINTAINER)
        self.data = self.maintainer.get(self.path)
        self.author = person(state, self.data["author"]["username"])
        self.label = f"{self.project}!{self.iid}"
        self.branch = self.data["source_branch"]

    @property
    def source(self) -> str:
        """The project its branch is in: a fork, maybe."""
        if self.data["source_project_id"] == self.data["target_project_id"]:
            return self.project
        return self.author.get(f"projects/{self.data['source_project_id']}")["path_with_namespace"]

    @contextmanager
    def checkout(self) -> Iterator[Path]:
        if self.data["state"] != "opened":
            raise Problem(f"{self.label} is {self.data['state']}")
        with tempfile.TemporaryDirectory(prefix="gitlab-lab-") as parent:
            folder = Path(parent) / "work"
            url = f"{self.state.url}/{self.source}.git"
            self.author.git(Path(parent), "clone", "--quiet", "--branch", self.branch, url, str(folder))
            target = f"+refs/heads/{self.data['target_branch']}:refs/lab/target"
            self.author.git(folder, "fetch", "--quiet", f"{self.state.url}/{self.project}.git", target)
            profile = self.author.get("user")
            git(folder, "config", "user.name", profile["name"])
            git(folder, "config", "user.email", profile["email"])
            yield folder

    def send(self, folder: Path, *flags: str) -> str:
        self.author.push(folder, self.source, *flags, f"HEAD:refs/heads/{self.branch}")
        head = git(folder, "rev-parse", "HEAD").strip()
        wait_for_head(self.author, self.project, self.iid, head)
        return head


def _added_lines(folder: Path) -> dict[str, list[int]]:
    """Numbers of the lines the branch added, by file, code first."""
    diff = git(folder, "diff", "--unified=0", "--no-renames", "--diff-filter=d", "refs/lab/target...HEAD")
    added: dict[str, list[int]] = {}
    path = ""
    for line in diff.splitlines():
        if line.startswith("+++ b/"):
            path = line.removeprefix("+++ b/")
        elif match := re.match(r"@@ -\S+ \+(\d+)(?:,(\d+))? @@", line):
            first, count = int(match[1]), int(match[2] or 1)
            added.setdefault(path, []).extend(range(first, first + count))
    code = {path: lines for path, lines in added.items() if lines and Path(path).suffix in COMMENT}
    return dict(sorted(code.items(), key=lambda entry: "test" in entry[0]))


def push(request: Request, how: str, file: str | None, line: int | None, count: int) -> str:
    """One more commit: `edit` rewrites a line, `shift` adds lines above, `cut` takes some away."""
    with request.checkout() as folder:
        added = _added_lines(folder)
        if file is None:
            if not added:
                raise Problem(f"{request.label} adds no code to change; name a file with --file")
            file = next(iter(added))
        path = folder / file
        if not path.is_file() or not path.resolve().is_relative_to(folder.resolve()):
            raise Problem(f"there is no {file} on {request.branch}")
        mark = COMMENT.get(path.suffix, "")
        lines = path.read_text().splitlines(keepends=True)
        at = line or (1 if how == "shift" else added.get(file, [1])[0])
        if not 1 <= at <= len(lines):
            raise Problem(f"{file} has {len(lines)} lines")
        number = len(git(folder, "rev-list", "HEAD").splitlines())
        if how == "shift":
            lines[at - 1 : at - 1] = [f"{mark}Note {number}.{n}.\n" for n in range(1, count + 1)]
            what = f"Add {count} lines above line {at} of {file}"
        elif how == "cut":
            del lines[at - 1 : at - 1 + count]
            what = f"Take {count} lines out of {file}, from line {at}"
        else:
            lines[at - 1] = f"{lines[at - 1].rstrip()}  {mark}revised {number}\n"
            what = f"Revise line {at} of {file}"
        path.write_text("".join(lines))
        git(folder, "commit", "--quiet", "--all", "--message", what)
        head = request.send(folder)
    return f"{request.author.username} pushed {head[:10]} to {request.label}: {what}"


def force_push(request: Request, rebase: bool) -> str:
    with request.checkout() as folder:
        if rebase:
            git(folder, "rebase", "--quiet", "refs/lab/target")
            if git(folder, "rev-parse", "HEAD").strip() == request.data["sha"]:
                raise Problem(f"{request.label} is on top of its target already")
            what = f"rebased onto {request.data['target_branch']}"
        else:
            base = git(folder, "merge-base", "refs/lab/target", "HEAD").strip()
            git(folder, "reset", "--quiet", "--soft", base)
            git(folder, "commit", "--quiet", "--message", request.data["title"])
            what = "all commits made one"
        head = request.send(folder, "--force")
    return f"{request.author.username} force-pushed {head[:10]} to {request.label}: {what}"


def discussions(request: Request) -> list[dict]:
    """Those that can be resolved, the oldest first."""
    found = request.maintainer.get(f"{request.path}/discussions?per_page=100")
    return [talk for talk in found if talk["notes"][0]["resolvable"]]


def is_open(talk: dict) -> bool:
    return not all(note["resolved"] for note in talk["notes"] if note["resolvable"])


def _pick(request: Request, wanted: str | None, opened: bool = True) -> dict:
    """By the beginning of its id, or the last the reviewer began that is open or, if not
    `opened`, resolved."""
    talks = discussions(request)
    if wanted:
        talks = [talk for talk in talks if talk["id"].startswith(wanted)]
    else:
        talks = [
            talk for talk in talks
            if is_open(talk) == opened and talk["notes"][0]["author"]["username"] == seed.REVIEWER
        ]  # fmt: skip
    if not talks:
        raise Problem(f"{request.label} has no such discussion; see `lab discussions`")
    return talks[-1]


def reply(request: Request, text: str, to: str | None) -> str:
    talk = _pick(request, to)
    request.author.post(f"{request.path}/discussions/{talk['id']}/notes", body=text)
    return f"{request.author.username} answered in {talk['id'][:8]} of {request.label}"


def resolve(request: Request, to: str | None, resolved: bool) -> str:
    talk = _pick(request, to, opened=resolved)
    request.author.put(f"{request.path}/discussions/{talk['id']}", resolved=resolved)
    word = "resolved" if resolved else "reopened"
    return f"{request.author.username} {word} {talk['id'][:8]} of {request.label}"


def merge(request: Request) -> str:
    seed.merge(request.maintainer, request.project, request.iid)
    return f"{request.maintainer.username} merged {request.label}"


def set_state(request: Request, event: str) -> str:
    request.author.put(request.path, state_event=event)
    return f"{request.author.username}: {event} {request.label}"


def set_checks(request: Request, state: str) -> str:
    seed.checks(request.author, request.source, request.branch, request.data["sha"], state)
    return f"the checks of {request.label}: {state}"


def listed(state: State) -> list[tuple[str, dict]]:
    """Every merge request there is, with its short name if it has one."""
    names = {place: name for name, place in state.requests.items()}
    maintainer = person(state, seed.MAINTAINER)
    found = []
    for name in seed.REPOSITORIES:
        project = f"{seed.GROUP}/{name}"
        path = f"projects/{quoted(project)}/merge_requests?state=all&sort=asc&per_page=100"
        for request in maintainer.get(path):
            found.append((names.get((project, request["iid"]), ""), request))
    return found
