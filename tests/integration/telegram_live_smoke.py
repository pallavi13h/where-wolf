"""Send at most one Telegram API request from a disposable fixture test."""

import argparse
import json
from pathlib import Path
import time
from urllib.error import URLError
from urllib.request import urlopen

from final_deployment_smoke import Project, RELEASE, ROOT, poll


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jpeg", type=Path, required=True, help="known Wolf-positive 800 × 600 JPEG")
    parser.add_argument("--send", action="store_true", required=True, help="authorize one real Telegram attempt")
    options = parser.parse_args()
    fixture = options.jpeg.resolve()
    if not fixture.is_file():
        parser.error("--jpeg must be an existing image")
    for name in ("telegram_bot_token", "telegram_chat_id"):
        if not (ROOT / "secrets" / name).is_file():
            raise SystemExit(f"Create the local secret file first: secrets/{name}")

    RELEASE.local_images()
    project = Project(ROOT)
    project.env.pop("COMPOSE_FILE")
    project.env["COMPOSE_PROJECT_NAME"] = project.env["COMPOSE_PROJECT_NAME"].replace("final-smoke", "telegram-live")
    project.env["TELEGRAM_TEST_JPEG"] = str(fixture)

    def compose(*args):
        return project.compose("--env-file", ".env.example", "-f", "compose.yaml",
                               "-f", "compose.telegram.yaml", "-f", "compose.telegram-demo.yaml", *args)

    print(f"Testing isolated project {project.env['COMPOSE_PROJECT_NAME']}", flush=True)
    compose("config", "--quiet")
    try:
        compose("up", "-d", "--no-build", "inference", "event-manager")
        endpoint = "http://" + compose("port", "event-manager", "8003").decode().strip()

        def status(path):
            try:
                with urlopen(endpoint + path, timeout=3) as response:
                    return json.load(response)
            except URLError as error:
                raise ValueError("Local event manager HTTP endpoint is still starting") from error

        workers = poll(lambda: status("/notifications"), lambda data: data["telegram"]["mode"] == "enabled",
                       "Telegram event manager startup", seconds=25)
        assert workers["speaker"]["mode"] == "disabled"
        assert workers["telegram"]["attempts"] == 0
        compose("exec", "-T", "event-manager", "sh", "-ec",
                'test -r /run/secrets/telegram_bot_token && test -r /run/secrets/telegram_chat_id && test ! -e /dev/snd')
        print("Compiled event manager initialized with mounted credential files. Speaker is disabled.", flush=True)
        poll(lambda: project.docker("inspect", "--format", "{{.State.Health.Status}}",
                                    compose("ps", "-q", "inference").decode().strip()).decode().strip(),
             lambda health: health == "healthy", "inference readiness", seconds=120)
        compose("up", "-d", "--no-build", "camera")
        deadline = time.monotonic() + 120
        while time.monotonic() < deadline:
            worker = status("/notifications")["telegram"]
            if worker["attempts"]:
                break
            time.sleep(0.5)
        else:
            raise RuntimeError("No Telegram API attempt was observed")
        compose("stop", "-t", "5", "camera")
        workers = poll(lambda: status("/notifications"), lambda data: data["telegram"]["completed"] == 1,
                       "Telegram result", seconds=20)
        telegram = workers["telegram"]
        print(f"Telegram attempts={telegram['attempts']} outcome={telegram['last_outcome']}. "
              f"Speaker mode={workers['speaker']['mode']} attempts={workers['speaker']['attempts']}.", flush=True)
        assert telegram["attempts"] == 1
        assert workers["speaker"]["mode"] == "disabled" and workers["speaker"]["attempts"] == 0
        assert telegram["last_outcome"] == "photo_sent", "Telegram did not acknowledge a photo"
        matched = poll(lambda: status("/photos"), lambda rows: any(
            row["telegram"] == "photo_sent" and row["speaker"] == "disabled" for row in rows
        ), "confirmed photo_sent event", seconds=10)
        event = next(row for row in matched if row["telegram"] == "photo_sent")
        print(f"Telegram acknowledged the Wolf photo for event {event['id']}.", flush=True)
    finally:
        compose("down", "-t", "5")


if __name__ == "__main__":
    main()
