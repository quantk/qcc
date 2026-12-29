"""How git gets into the lab as the reviewer, over http and ssh, without anything of the
user's: a key of its own and a configuration to point `GIT_CONFIG_GLOBAL` at.
"""

from __future__ import annotations

import shlex
import subprocess
from pathlib import Path

import server
import state as remembered
from state import Problem, State

FILES = ("ssh_key", "ssh_key.pub", "known_hosts", "ssh_config", "gitconfig")


def _file(name: str) -> Path:
    return remembered.path().parent / name


def new_key() -> str:
    """Makes the key; gives back its public half."""
    forget()
    made = subprocess.run(
        ["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "gitlab-lab", "-f", _file("ssh_key")],
        capture_output=True, text=True,
    )  # fmt: skip
    if made.returncode != 0:
        raise Problem(f"ssh-keygen failed: {made.stderr.strip()}")
    return _file("ssh_key.pub").read_text().strip()


def forget() -> None:
    for name in FILES:
        _file(name).unlink(missing_ok=True)


def helper(lab: Path) -> list[str]:
    """The values of `credential.helper`. The empty one keeps the token out of the helpers
    named before, which would store it."""
    return ["", f"!{shlex.quote(str(lab))} credential"]


def write(state: State, lab: Path) -> Path:
    """Written anew each time: `lab` may be in another worktree than before. What the user's
    own files say of other servers stays in force, and their keys are not offered to the lab."""
    hosts = "".join(
        f"[127.0.0.1]:{state.ssh_port} {' '.join(line.split()[:2])}\n" for line in server.host_keys()
    )
    _file("known_hosts").write_text(hosts)
    _file("ssh_config").write_text(f"""\
Host 127.0.0.1
  IdentityFile "{_file("ssh_key")}"
  IdentitiesOnly yes
  IdentityAgent none
  UserKnownHostsFile "{_file("known_hosts")}"
Host * !127.0.0.1
  Include ~/.ssh/config
""")
    ssh = f"ssh -F {shlex.quote(str(_file('ssh_config')))}"
    helpers = "".join(f"  helper = {_value(value)}\n" for value in helper(lab))
    _file("gitconfig").write_text(f"""\
[include]
  path = ~/.config/git/config
  path = ~/.gitconfig
[core]
  sshCommand = {_value(ssh)}
[credential "{state.url}"]
{helpers}""")
    return _file("gitconfig")


def _value(text: str) -> str:
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'
