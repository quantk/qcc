"""GitLab as one person sees it: its REST API and git over HTTP."""

from __future__ import annotations

import base64
import json
import os
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from pathlib import Path
from typing import Any

from state import Problem


class Gitlab:
    def __init__(self, url: str, username: str, token: str) -> None:
        self.url = url
        self.username = username
        self._token = token

    def call(self, method: str, path: str, /, **body: Any) -> Any:
        request = urllib.request.Request(
            f"{self.url}/api/v4/{path}",
            method=method,
            data=json.dumps(body).encode() if body else None,
            headers={"PRIVATE-TOKEN": self._token, "Content-Type": "application/json"},
        )
        try:
            with urllib.request.urlopen(request, timeout=60) as answer:
                said = answer.read()
        except urllib.error.HTTPError as refusal:
            why = refusal.read().decode(errors="replace")[:500]
            raise Problem(f"GitLab refused {method} {path}: {refusal.code} {why}") from None
        except OSError as error:
            raise Problem(f"GitLab does not answer: {error}") from None
        return json.loads(said) if said else None

    def get(self, path: str) -> Any:
        return self.call("GET", path)

    def post(self, path: str, /, **body: Any) -> Any:
        return self.call("POST", path, **body)

    def put(self, path: str, /, **body: Any) -> Any:
        return self.call("PUT", path, **body)

    def git(self, folder: Path, *args: str) -> str:
        """Runs git with this person's token, which is neither in the arguments nor on disk."""
        basic = base64.b64encode(f"{self.username}:{self._token}".encode()).decode()
        return git(
            folder,
            *args,
            env={
                "GIT_CONFIG_COUNT": "1",
                "GIT_CONFIG_KEY_0": f"http.{self.url}/.extraHeader",
                "GIT_CONFIG_VALUE_0": f"Authorization: Basic {basic}",
            },
        )

    def push(self, folder: Path, project: str, *args: str) -> None:
        self.git(folder, "push", "--quiet", f"{self.url}/{project}.git", *args)


def git(folder: Path, *args: str, env: dict[str, str] | None = None) -> str:
    """Git without the machine's configuration: no signing, hooks or helpers of the user's."""
    clean = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
    alone = {
        "GIT_CONFIG_GLOBAL": "/dev/null",
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_TERMINAL_PROMPT": "0",
        "LC_ALL": "C.UTF-8",
    }
    done = subprocess.run(
        ["git", *args], cwd=folder, env=clean | alone | (env or {}), capture_output=True, text=True
    )
    if done.returncode != 0:
        raise Problem(f"git {args[0]} failed: {(done.stderr or done.stdout).strip()[-1500:]}")
    return done.stdout


def quoted(project: str) -> str:
    return urllib.parse.quote(project, safe="")


def of_request(project: str, iid: int) -> str:
    return f"projects/{quoted(project)}/merge_requests/{iid}"


def wait_for[T](what: str, look: Callable[[], T | None], seconds: float = 90) -> T:
    """GitLab does much of its work after it has answered."""
    end = time.monotonic() + seconds
    while (found := look()) is None:
        if time.monotonic() > end:
            raise Problem(f"waited {seconds:.0f} s for {what}")
        time.sleep(0.3)
    return found


def wait_for_head(person: Gitlab, project: str, iid: int, head: str) -> dict:
    """Until the merge request knows of a push: its own note of the commits comes with it."""

    def look() -> dict | None:
        request = person.get(of_request(project, iid))
        refs = request.get("diff_refs") or {}
        return request if request["sha"] == refs.get("head_sha") == head else None

    return wait_for(f"{project}!{iid} to see its new commits", look)
