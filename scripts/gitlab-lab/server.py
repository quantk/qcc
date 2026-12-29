"""The container: one GitLab CE that only this machine reaches and that tells nobody of itself."""

from __future__ import annotations

import json
import subprocess
import time
import urllib.error
import urllib.request

from state import Problem, State, say

IMAGE = (
    "gitlab/gitlab-ce:19.6.4-ce.0"
    "@sha256:1479c25f46fd57b3aee2f4075180b8d12545f4675c160f5f2d30ca07f8e027ed"
)
NAME = "qcc-gitlab-lab"
# Every one of these is made here and removed by exactly this name.
VOLUMES = {
    f"{NAME}-config": "/etc/gitlab",
    f"{NAME}-logs": "/var/log/gitlab",
    f"{NAME}-data": "/var/opt/gitlab",
    f"{NAME}-snapshot": "/var/opt/gitlab-lab-snapshot",
}
LABEL = "dev.quantick.qcc.gitlab-lab"
MEMORY = "4g"
READY_TIMEOUT = 15 * 60

# One Puma process and a small Sidekiq: it serves a few people, not a company. What is
# off would take memory (monitoring, the agent server) or a port (registry, Pages).
OMNIBUS = """
external_url 'http://127.0.0.1:{http}'
gitlab_rails['gitlab_shell_ssh_port'] = {ssh}
gitlab_rails['time_zone'] = 'UTC'

puma['worker_processes'] = 0
puma['max_threads'] = 4
sidekiq['concurrency'] = 5
postgresql['shared_buffers'] = '128MB'
postgresql['max_worker_processes'] = 4
gitlab_rails['env'] = {{ 'MALLOC_CONF' => 'dirty_decay_ms:1000,muzzy_decay_ms:1000' }}
gitaly['env'] = {{ 'MALLOC_CONF' => 'dirty_decay_ms:1000,muzzy_decay_ms:1000' }}

prometheus_monitoring['enable'] = false
gitlab_kas['enable'] = false
gitlab_rails['gitlab_kas_enabled'] = false
registry['enable'] = false
gitlab_pages['enable'] = false
letsencrypt['enable'] = false
gitlab_rails['packages_enabled'] = false
gitlab_rails['lfs_enabled'] = false

gitlab_rails['smtp_enable'] = false
gitlab_rails['gitlab_email_enabled'] = false
gitlab_rails['incoming_email_enabled'] = false
gitlab_rails['usage_ping_enabled'] = false
gitlab_rails['initial_gitlab_product_usage_data'] = false
gitlab_rails['gravatar_plain_url'] = 'http://127.0.0.1:{http}/no-gravatar'
gitlab_rails['gravatar_ssl_url'] = 'http://127.0.0.1:{http}/no-gravatar'
"""


def docker(*args: str, stdin: str | None = None, check: bool = True) -> str:
    try:
        done = subprocess.run(
            ["docker", *args], input=stdin, capture_output=True, text=True, check=False
        )
    except FileNotFoundError:
        raise Problem("docker is not installed") from None
    if check and done.returncode != 0:
        said = (done.stderr or done.stdout).strip()
        raise Problem(f"docker {args[0]} failed: {said[-2000:]}")
    return done.stdout


def _label_of(kind: str, name: str) -> str | None:
    """What our label says on the thing of this name, `None` if there is no such thing."""
    path = "{{json .Config.Labels}}" if kind == "container" else "{{json .Labels}}"
    said = subprocess.run(
        ["docker", kind, "inspect", "--format", path, name], capture_output=True, text=True
    )
    if said.returncode != 0:
        if "no such" in said.stderr.lower() or "not found" in said.stderr.lower():
            return None
        raise Problem(said.stderr.strip())
    return (json.loads(said.stdout) or {}).get(LABEL, "")


def _is_ours(kind: str, name: str) -> bool:
    label = _label_of(kind, name)
    if label is None:
        return False
    if not label:
        raise Problem(f"there is a {kind} {name} that this script did not make; it is left alone")
    return True


def exists() -> bool:
    return _is_ours("container", NAME)


def running() -> bool:
    return exists() and docker("inspect", "--format", "{{.State.Running}}", NAME).strip() == "true"


def leftovers() -> bool:
    """Data of a lab, with or without its container."""
    return _is_ours("volume", f"{NAME}-data")


def create(state: State) -> None:
    label = f"{LABEL}=1"
    for volume in VOLUMES:
        if not _is_ours("volume", volume):
            docker("volume", "create", "--label", label, volume)
    if not _is_ours("network", NAME):
        # Without masquerading nothing that leaves the bridge can be answered, so the
        # container reaches neither the internet nor the LAN. Published ports still work.
        docker(
            "network", "create", "--label", label,
            "--opt", "com.docker.network.bridge.enable_ip_masquerade=false", NAME,
        )  # fmt: skip
    mounts = [f"--volume={name}:{path}" for name, path in VOLUMES.items()]
    docker(
        "create", "--name", NAME, "--label", label, "--hostname", "gitlab-lab.invalid",
        "--restart", "no", "--memory", MEMORY, "--shm-size", "256m",
        # Docker's own resolver would ask the machine's on the container's behalf.
        "--network", NAME, "--dns", "127.0.0.1",
        "--publish", f"127.0.0.1:{state.http_port}:{state.http_port}",
        "--publish", f"127.0.0.1:{state.ssh_port}:22",
        "--log-driver", "local", "--log-opt", "max-size=10m", "--log-opt", "max-file=2",
        "--env", "GITLAB_OMNIBUS_CONFIG=" + OMNIBUS.format(http=state.http_port, ssh=state.ssh_port),
        *mounts, IMAGE,
    )  # fmt: skip


def start() -> None:
    docker("start", NAME)


def stop() -> None:
    # PostgreSQL gets the time to write its last pages.
    docker("stop", "--time", "120", NAME)


def answers(state: State) -> bool:
    try:
        urllib.request.urlopen(f"{state.url}/api/v4/version", timeout=10)
    except urllib.error.HTTPError as refusal:
        # Asked without a token: Rails is there to refuse.
        return refusal.code == 401
    except OSError:
        return False
    return True


def wait_ready(state: State) -> None:
    say("waiting for GitLab to answer (a few minutes the first time)")
    end = time.monotonic() + READY_TIMEOUT
    while time.monotonic() < end:
        if answers(state):
            return
        if not running():
            raise Problem(f"the container stopped; see `docker logs {NAME}`")
        time.sleep(3)
    raise Problem(f"GitLab did not answer in {READY_TIMEOUT // 60} min; see `docker logs {NAME}`")


def rails(script: str) -> str:
    """Runs Ruby inside GitLab. The script goes over stdin: arguments are in every `ps`."""
    return docker("exec", "--interactive", NAME, "gitlab-rails", "runner", "-", stdin=script)


def host_keys() -> list[str]:
    return _shell("cat /etc/gitlab/ssh_host_*_key.pub").splitlines()


def _shell(script: str) -> str:
    return docker("exec", NAME, "bash", "-euc", script)


SNAPSHOT = VOLUMES[f"{NAME}-snapshot"]
DATA = VOLUMES[f"{NAME}-data"]


# `gitlab-ctl stop` stops one service after another and gives each only 7 seconds.
SERVICES = "cd /opt/gitlab/service;"


def take_snapshot(state: State) -> None:
    say("keeping a copy of the data to reset to")
    _shell(
        # Sidekiq puts what it has not finished back into Redis, which has to be there.
        f"{SERVICES} sv -w 60 stop puma sidekiq; sv -w 60 stop *;"
        f" rm -rf {SNAPSHOT}/data {SNAPSHOT}/new; mkdir {SNAPSHOT}/new;"
        f" cp -a {DATA}/. {SNAPSHOT}/new; mv {SNAPSHOT}/new {SNAPSHOT}/data; sv start *"
    )
    wait_ready(state)


def restore_snapshot(state: State) -> None:
    _shell(
        # These two take half a minute to end by themselves, and their data goes anyway.
        f"test -d {SNAPSHOT}/data; {SERVICES} sv down *; sv kill puma sidekiq; sv -w 60 stop *;"
        f" find {DATA} -mindepth 1 -delete; cp -a {SNAPSHOT}/data/. {DATA}; sv start *"
    )
    wait_ready(state)


def remove() -> list[str]:
    """The container, its network and volumes; gives back what was there."""
    gone = []
    if _is_ours("container", NAME):
        docker("rm", "--force", NAME)
        gone.append(f"container {NAME}")
    if _is_ours("network", NAME):
        docker("network", "rm", NAME)
        gone.append(f"network {NAME}")
    for volume in VOLUMES:
        if _is_ours("volume", volume):
            docker("volume", "rm", volume)
            gone.append(f"volume {volume}")
    return gone


def usage() -> tuple[str, str]:
    """Memory in use, and the bytes on disk of every volume."""
    memory = docker("stats", "--no-stream", "--format", "{{.MemUsage}}", NAME).strip()
    sizes = _shell(f"du -shc {' '.join(VOLUMES.values())} | tail -1 | cut -f1").strip()
    return memory, sizes
