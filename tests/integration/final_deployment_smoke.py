"""Verify the bundled Compose file in a disposable, registry-free test project."""

import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import uuid


ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "export_final", ROOT / "infrastructure/raspberry-pi/export-final.py",
)
RELEASE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(RELEASE)
PORTS = {"inference": 8001, "camera": 8002, "event-manager": 8003, "dashboard": 8080}
GET = r'''
exec 3<>"/dev/tcp/$1/$2"
printf 'GET %s HTTP/1.0\r\nHost: %s\r\nConnection: close\r\n\r\n' "$3" "$1" >&3
cat <&3
'''


def poll(read, predicate, label, seconds=100):
    deadline = time.monotonic() + seconds
    latest = None
    while time.monotonic() < deadline:
        try:
            latest = read()
            if predicate(latest):
                return latest
        except (ValueError, KeyError, subprocess.SubprocessError):
            pass
        time.sleep(0.7)
    raise AssertionError(f"{label} timed out. Last response: {latest}")


class Project:
    def __init__(self, directory):
        self.directory = directory
        self.env = RELEASE.docker_env()
        self.env["COMPOSE_PROJECT_NAME"] = "where-wolf-final-smoke-" + uuid.uuid4().hex[:8]
        self.env["COMPOSE_FILE"] = os.pathsep.join(("compose.yaml", "offline.json"))

    def docker(self, *args, timeout=60, quiet=False):
        return subprocess.check_output(
            ["docker", *args], cwd=self.directory, env=self.env, timeout=timeout,
            stderr=subprocess.DEVNULL if quiet else None,
        )

    def compose(self, *args, **kwargs):
        return self.docker("compose", *args, **kwargs)

    def request(self, service, path, via=None):
        output = self.compose(
            "exec", "-T", via or service, "bash", "-ec", GET, "http-check",
            service, str(PORTS[service]), path, quiet=True, timeout=15,
        )
        headers, body = output.split(b"\r\n\r\n", 1)
        status = int(headers.split(b" ", 2)[1])
        return status, headers.lower(), body

    def json(self, service, path, via=None):
        status, _, body = self.request(service, path, via)
        if status != 200:
            raise ValueError(f"{service} {path}: HTTP {status}")
        return json.loads(body)

    def cid(self, service):
        return self.compose("ps", "-q", service).decode().strip()

    def gallery(self):
        return self.json("event-manager", "/photos")


def verify_bundle(bundle):
    sums = {}
    for line in (bundle / "SHA256SUMS").read_text(encoding="utf-8").splitlines():
        sha256, filename = line.split("  ", 1)
        sums[filename] = sha256
    shipped = set(RELEASE.FILES) | {".env.example", RELEASE.MANIFEST, RELEASE.ARCHIVE}
    assert set(sums) == shipped
    assert {file.name for file in bundle.iterdir()} == shipped | {"SHA256SUMS"}
    for filename, sha256 in sums.items():
        assert RELEASE.digest(bundle / filename) == sha256, filename
    records = {record["tag"]: record for record in
               json.loads((bundle / RELEASE.MANIFEST).read_text(encoding="utf-8"))["images"]}
    RELEASE.validate_archive(bundle / RELEASE.ARCHIVE, records)
    print("Release checksums, four ARM64 manifest entries, image configurations and layer hashes verified", flush=True)


def check_defaults(project):
    original = json.loads(project.docker("compose", "-f", "compose.yaml", "config", "--format", "json"))
    assert set(original["services"]) == PORTS.keys()
    assert {service["image"] for service in original["services"].values()} == RELEASE.RELEASE.keys()
    for name, service in original["services"].items():
        assert service["platform"] == "linux/arm64"
        assert service["pull_policy"] == "never" and service["restart"] == "unless-stopped"
        assert not any(key in service for key in ("build", "devices", "privileged", "secrets"))
        for mount in service.get("volumes", []):
            assert mount["type"] == "volume", (name, mount["type"])
        if name == "dashboard":
            [published] = service["ports"]
            assert (str(published["published"]), published["target"]) == ("8080", 8080)
        else:
            assert "ports" not in service

    # The test network blocks container egress. Compose itself uses the release's
    # pull_policy: never on the otherwise unchanged four-service configuration.
    (project.directory / "offline.json").write_text(json.dumps({
        "networks": {"default": {"internal": True}},
        "services": {"camera": {"environment": {"INFERENCE_TIMEOUT_SECONDS": "45"}}},
    }), encoding="utf-8")
    project.compose("up", "-d")
    for service in PORTS:
        poll(lambda: project.json(service, "/health"), lambda health: health["status"] == "healthy",
             f"{service} readiness")
        poll(lambda: project.docker("inspect", "--format", "{{.State.Health.Status}}", project.cid(service)).decode().strip(),
             lambda health: health == "healthy", f"{service} Docker health")
        project.compose("exec", "-T", service, "sh", "-ec",
                        '! command -v python && ! command -v python3 && test ! -e /dev/snd && test ! -S /var/run/docker.sock')
        project.compose("exec", "-T", service, "sh", "-ec", "! grep -q '^[^[:space:]]*[[:space:]]\\+00000000[[:space:]]' /proc/net/route")
    assert project.docker("network", "inspect", "--format", "{{.Internal}}",
                          project.env["COMPOSE_PROJECT_NAME"] + "_default").strip() == b"true"
    assert project.json("dashboard", "/health")["metrics_source"] == "mock"
    workers = project.json("event-manager", "/notifications")
    assert all(workers[worker]["mode"] == "disabled" for worker in ("speaker", "telegram"))
    for service in ("camera", "dashboard"):
        assert project.request(service, "/stream")[0] == 404
    print("Default four-service Compose startup passed on the internal network with no Python, sound device or live stream. Both workers are disabled.", flush=True)


def check_alerts(project, fixture):
    # Use only synthetic secret files in this egress-blocked test. Mock mode
    # exercises alert processing without opening or transmitting credentials.
    secrets = project.directory / "secrets"
    secrets.mkdir()
    for filename in ("telegram_bot_token", "telegram_chat_id"):
        file = secrets / filename
        file.write_text("placeholder for mount validation\n", encoding="ascii")
        file.chmod(0o644)
    project.env["COMPOSE_FILE"] += os.pathsep + "compose.telegram.yaml"
    (project.directory / "offline.json").write_text(json.dumps({
        "networks": {"default": {"internal": True}},
        "services": {
            "camera": {"environment": {
                "CAMERA_MODE": "mock", "CAMERA_MOCK_JPEG": "/fixtures/wolf.jpg",
                "INFERENCE_TIMEOUT_SECONDS": "45", "CAMERA_EVENT_MAX_AGE_SECONDS": "45",
            }, "volumes": [{"type": "bind", "source": str(fixture), "target": "/fixtures/wolf.jpg", "read_only": True}]},
            "event-manager": {"environment": {
                "TELEGRAM_MODE": "mock", "SPEAKER_MODE": "mock", "ALERT_CLASS": "Wolf",
                "ALERT_CONSECUTIVE_FRAMES": "1", "FRAME_MAX_AGE_SECONDS": "45",
                "TELEGRAM_COOLDOWN_SECONDS": "0", "SPEAKER_COOLDOWN_SECONDS": "0",
            }},
        },
    }), encoding="utf-8")
    project.compose("stop", "-t", "5", "dashboard")
    project.compose("up", "-d", "camera")
    project.compose("exec", "-T", "event-manager", "sh", "-ec",
                    'test -r /run/secrets/telegram_bot_token && test -r /run/secrets/telegram_chat_id')

    for attempt in range(6):
        try:
            gallery = poll(project.gallery, lambda rows: len(rows) == 5 and all(
                row["telegram"] == "mocked" and row["speaker"] == "mocked" for row in rows
            ), "five confirmed photos with independent mock alerts", seconds=65 if attempt == 0 else 25)
            break
        except AssertionError:
            if attempt == 5:
                raise
            # On fast hosts an uninterrupted Wolf sequence correctly confirms only once.
            project.compose("restart", "-t", "5", "camera")
    assert not project.cid("dashboard")
    print("Both mock workers processed the five Wolf events with the dashboard stopped. Dummy secret mounts were readable.", flush=True)

    project.compose("stop", "-t", "5", "camera")
    gallery = project.gallery()
    ids = [row["id"] for row in gallery]
    original = fixture.read_bytes()
    for photo_id in ids:
        assert project.request("event-manager", "/photos/" + photo_id)[2] == original
    manager = project.cid("event-manager")
    project.compose("up", "-d", "--no-deps", "--force-recreate", "event-manager")
    assert project.cid("event-manager") != manager
    restored = poll(project.gallery, lambda rows: [row["id"] for row in rows] == ids, "five persisted gallery records")
    assert [(row["telegram"], row["speaker"]) for row in restored] == [
        (row["telegram"], row["speaker"]) for row in gallery]
    project.compose("exec", "-T", "event-manager", "sh", "-ec", 'set -- /data/gallery/*.jpg; test "$#" -eq 5')

    project.compose("up", "-d", "dashboard")
    count = project.json("inference", "/metrics", via="dashboard")["predictions"]["total"]
    for photo_id in ids:
        status, headers, body = poll(
            lambda: project.request("dashboard", "/api/photos/" + photo_id),
            lambda response: response[0] == 200, "dashboard gallery proxy readiness",
        )
        assert status == 200 and b"content-type: image/jpeg" in headers and body == original
    assert project.json("inference", "/metrics", via="dashboard")["predictions"]["total"] == count
    print("All five original JPEGs and alert statuses survived event-manager recreation. Gallery reads did not change the V3 prediction count.", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, default=RELEASE.OUTPUT)
    parser.add_argument("--jpeg", type=Path, required=True, help="existing Wolf-positive 800 × 600 JPEG")
    options = parser.parse_args()
    fixture = options.jpeg.resolve()
    if not fixture.is_file():
        parser.error("--jpeg must be an existing image")
    verify_bundle(options.bundle)
    with tempfile.TemporaryDirectory(prefix="where-wolf-final-smoke-") as directory:
        working = Path(directory)
        for name in ("compose.yaml", "compose.telegram.yaml"):
            shutil.copyfile(options.bundle / name, working / name)
        shutil.copyfile(options.bundle / ".env.example", working / ".env")
        project = Project(working)
        try:
            print(f"Testing isolated project {project.env['COMPOSE_PROJECT_NAME']}", flush=True)
            check_defaults(project)
            check_alerts(project, fixture)
        finally:
            if (working / "offline.json").exists():
                project.compose("down", "-t", "5")


if __name__ == "__main__":
    main()
