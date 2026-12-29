"""What the lab remembers between runs: where it listens, who is in it and their keys.

One file for every worktree of the repository, in the main checkout: the container is one
for the machine too, and a worktree is deleted with its task.
"""

from __future__ import annotations

import contextlib
import fcntl
import json
import os
import subprocess
import sys
from collections.abc import Iterator
from dataclasses import asdict, dataclass, field
from pathlib import Path

HTTP_PORT = 18929
SSH_PORT = 18922

# Nothing in it yet; being filled, and good for nothing if that was cut short; ready;
# being put back to the snapshot.
EMPTY, SEEDING, READY, RESETTING = "empty", "seeding", "ready", "resetting"


class Problem(Exception):
    """Told to the user as it is, without a traceback."""


def say(message: str) -> None:
    print(f"gitlab-lab: {message}", file=sys.stderr, flush=True)


def _folder() -> Path:
    if chosen := os.environ.get("QCC_GITLAB_LAB_DIR"):
        return Path(chosen).absolute()
    # Git that asks for a credential says in the environment which repository it is in.
    clean = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
    common = subprocess.run(
        ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"],
        cwd=Path(__file__).parent, env=clean, capture_output=True, text=True,
    )  # fmt: skip
    if common.returncode != 0:
        raise Problem("not in a git checkout; set QCC_GITLAB_LAB_DIR to a folder for the lab")
    return Path(common.stdout.strip()).parent / ".gitlab-lab"


@dataclass
class Person:
    id: int
    password: str
    token: str


@dataclass
class State:
    image: str
    http_port: int = HTTP_PORT
    ssh_port: int = SSH_PORT
    stage: str = EMPTY
    root_password: str = ""
    people: dict[str, Person] = field(default_factory=dict)
    # By the short name of the merge request: its project and number.
    requests: dict[str, tuple[str, int]] = field(default_factory=dict)

    @property
    def url(self) -> str:
        return f"http://127.0.0.1:{self.http_port}"


def path() -> Path:
    return _folder() / "lab.json"


def load() -> State | None:
    try:
        raw = json.loads(path().read_text())
    except FileNotFoundError:
        return None
    raw["people"] = {name: Person(**person) for name, person in raw["people"].items()}
    raw["requests"] = {name: (place[0], place[1]) for name, place in raw["requests"].items()}
    return State(**raw)


def save(state: State) -> None:
    file = path()
    new = file.with_suffix(".new")
    new.unlink(missing_ok=True)
    with open(os.open(new, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w") as out:
        json.dump(asdict(state), out, indent=2)
    new.replace(file)


def forget() -> None:
    path().unlink(missing_ok=True)


@contextlib.contextmanager
def alone() -> Iterator[None]:
    """One command at a time: several agents may use the lab."""
    folder = _folder()
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    # The folder ignores itself, also in a checkout whose .gitignore does not know it.
    (folder / ".gitignore").write_text("*\n")
    with open(folder / "lock", "w") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            say("another command is at work on the lab; waiting for it")
            fcntl.flock(lock, fcntl.LOCK_EX)
        yield
