"""Verify the ARM64 observability stack in Chromium and leave the demo running."""

import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import socket
import statistics
import sys
import time
import uuid
from urllib.request import urlopen

from camera_rust_smoke import get
from event_manager_smoke import poll
from v3_smoke import ARCHIVE_IMAGE_IDS, IMAGE, ROOT, docker


def available_port():
    with socket.socket() as test:
        try:
            test.bind(("127.0.0.1", 8080))
        except OSError:
            test.bind(("127.0.0.1", 0))
        return test.getsockname()[1]


def sample(container, seconds=12):
    start = time.monotonic()
    cpu, memory = [], []
    to_mib = {"B": 2**-20, "KiB": 2**-10, "MiB": 1, "GiB": 2**10}
    for index in range(1, 4):
        time.sleep(max(0, start + seconds * index / 3 - time.monotonic()))
        cpu_text, working_set, *_ = docker(
            "stats", "--no-stream", "--format", "{{.CPUPerc}} {{.MemUsage}}", container).split()
        match = re.fullmatch(r"([0-9.]+)(B|KiB|MiB|GiB)", working_set)
        assert match, working_set
        cpu.append(float(cpu_text.removesuffix("%")))
        memory.append(float(match[1]) * to_mib[match[2]])
    elapsed = time.monotonic() - start
    print(f"Dashboard ARM64 emulation, {elapsed:.1f} s, "
          f"{statistics.mean(cpu):.2f}% mean CPU across three Docker stats samples, "
          f"{statistics.median(memory):.2f} MiB median working set "
          f"({min(memory):.2f} to {max(memory):.2f} MiB)", flush=True)


def wait_photos(compose, manager, previous=None):
    for attempt in range(6):
        try:
            return poll(lambda: get(manager + "/photos"), lambda rows: len(rows) == 5
                        and (previous is None or rows[0]["id"] != previous)
                        and rows[0]["telegram"] == "mocked" and rows[0]["speaker"] == "mocked",
                        "V3 photographs and mock notifications", seconds=25 if attempt else 55)
        except AssertionError:
            if attempt == 5:
                raise
            # A quick inference host can produce one uninterrupted positive sequence.
            docker(*compose, "restart", "-t", "5", "camera")


def ui_edge_states(browser, url, expect):
    context = browser.new_context(viewport={"width": 390, "height": 844}, is_mobile=True, has_touch=True)
    page = context.new_page()
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    healthy = {"state": "healthy", "detail": "Ready"}
    snapshot = {
        "type": "snapshot", "metrics_source": "host", "alert_class": "Wolf",
        "health": {"camera": healthy, "inference": healthy},
        "event_manager": healthy, "link": "live", "photos": [], "notifications": {
            "telegram": {"mode": "disabled", "last_outcome": None},
            "speaker": {"mode": "disabled", "last_outcome": None}},
        "history": [{"timestamp_ms": int(time.time() * 1000), "host": {}, "detection": None}],
        "detection": None,
    }
    sockets = []

    def empty_socket(route):
        sockets.append(route)
        route.send(json.dumps(snapshot))

    page.route_web_socket("**/ws", empty_socket)
    page.route("**/api/photos/*", lambda route: route.fulfill(status=404, body=""))
    page.goto(url)
    expect(page.locator("#empty-title")).to_have_text("No confirmed wolf detections")
    for field in ("cpu", "memory", "temperature", "confirmed", "positive"):
        expect(page.locator("#" + field)).to_have_text("Unavailable")
    item = {
        "id": str(uuid.uuid4()), "camera_id": "camera-1", "captured_at_unix_ms": int(time.time() * 1000),
        "detection": {"class_name": "Wolf", "confidence": 0.9}, "telegram": "disabled", "speaker": "disabled",
    }
    sockets[0].send(json.dumps({"type": "gallery", "photos": [item]}))
    expect(page.get_by_role("button", name="Photo unavailable.", exact=False)).to_be_visible()
    assert not errors, errors
    context.close()
    print("Chromium verified empty gallery, unavailable readings, and a missing photograph", flush=True)


def photos_loaded(page, expect):
    expect(page.locator("#gallery img")).to_have_count(5, timeout=15_000)
    page.locator("#gallery").scroll_into_view_if_needed()
    poll(lambda: page.evaluate("[...document.querySelectorAll('#gallery img')].map(img => img.naturalWidth)"),
         lambda widths: widths == [800] * 5, "decoded gallery photographs", seconds=12)


def capture_mobile(browser, dashboard, output, expect, errors):
    mobile = browser.new_page(viewport={"width": 390, "height": 844}, is_mobile=True, has_touch=True)
    mobile.on("pageerror", lambda error: errors.append(str(error)))
    mobile.goto(dashboard)
    photos_loaded(mobile, expect)
    assert mobile.evaluate("document.documentElement.scrollWidth <= window.innerWidth")
    height = mobile.evaluate("document.documentElement.scrollHeight")
    mobile.set_viewport_size({"width": 390, "height": height})
    mobile.evaluate("Promise.all([...document.querySelectorAll('#gallery img')].map(img => img.decode()))")
    mobile.evaluate("window.scrollTo(0, 0)")
    mobile.screenshot(path=str(output / "dashboard-mobile.png"), full_page=True)
    mobile.close()


def exercise(compose, fixture, output, chromium):
    from playwright.sync_api import expect, sync_playwright

    def address(service, port):
        return "http://" + docker(*compose, "port", service, str(port))

    dashboard = address("dashboard", 8080)
    manager = address("event-manager", 8003)
    inference = address("inference", 8001)
    poll(lambda: get(dashboard + "/health"), lambda health: health["metrics_source"] == "mock", "dashboard readiness")
    dashboard_container = docker(*compose, "ps", "-q", "dashboard")
    docker("exec", dashboard_container, "where-wolf-dashboard", "healthcheck")
    (output / "url.txt").write_text(dashboard + "\n", encoding="utf-8")
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=str(chromium), headless=True)
        page = browser.new_page(viewport={"width": 1440, "height": 1080}, device_scale_factor=1, reduced_motion="reduce")
        errors, console_errors = [], []
        requests = Counter()
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.on("console", lambda message: console_errors.append((message.text, message.location))
                if message.type == "error" else None)
        page.on("request", lambda request: requests.update([request.url]) if "/api/photos/" in request.url else None)
        page.goto(dashboard, wait_until="domcontentloaded")
        expect(page.locator("#browser-status")).to_have_text("Connected")
        expect(page.locator("#metrics-source")).to_have_text("Mock host metrics")
        expect(page.locator("#cpu")).not_to_have_text("Unavailable")
        expect(page.locator("#inference-status")).to_have_text("Healthy", timeout=60_000)
        expect(page.locator("#camera-status")).to_have_text("Healthy", timeout=60_000)
        wait_photos(compose, manager)
        photos_loaded(page, expect)
        cards = page.locator("#gallery li")
        dates = [cards.nth(index).locator("time").get_attribute("datetime") for index in range(5)]
        assert dates == sorted(dates, reverse=True)
        for index in range(5):
            entry = cards.nth(index)
            expect(entry.locator(".event-id")).to_have_text(entry.get_attribute("data-event-id"))
            assert entry.locator(".confidence").inner_text().endswith("% confidence")
            assert "Telegram" in entry.inner_text() and "Speaker" in entry.inner_text()
        page.wait_for_timeout(2400)
        assert max(requests.values(), default=0) == 1, requests
        assert not console_errors, console_errors
        print("Chromium verified live updates, service health, five ordered photos and stable image loads", flush=True)

        docker(*compose, "stop", "-t", "5", "camera")
        expect(page.locator("#camera-status")).to_have_text("Disconnected", timeout=20_000)
        old = get(manager + "/photos")[0]["id"]
        prediction_count = get(inference + "/metrics")["predictions"]["total"]
        with urlopen(f"{dashboard}/api/photos/{old}", timeout=5) as response:
            assert response.read() == fixture.read_bytes()
            assert "immutable" in response.headers["Cache-Control"]
        assert get(inference + "/metrics")["predictions"]["total"] == prediction_count
        print("The dashboard returned the exact Wolf JPEG and V3's prediction count stayed flat", flush=True)

        docker(*compose, "stop", "-t", "5", "dashboard")
        expect(page.locator("#browser-status")).to_have_text("Disconnected", timeout=15_000)
        docker(*compose, "up", "-d", "--no-build", "camera")
        wait_photos(compose, manager, previous=old)
        docker(*compose, "up", "-d", "--no-build", "dashboard")
        expect(page.locator("#browser-status")).to_have_text("Connected", timeout=25_000)
        print("The browser reconnected and both mock workers processed a new alert while the dashboard was stopped", flush=True)

        docker(*compose, "stop", "-t", "5", "event-manager")
        expect(page.locator("#manager-status")).to_have_text("Disconnected", timeout=15_000)
        expect(page.locator("#confirmed")).to_have_text("Unavailable")
        expect(cards).to_have_count(5)
        docker(*compose, "up", "-d", "--no-build", "event-manager")
        expect(page.locator("#manager-status")).to_have_text("Healthy", timeout=30_000)
        expect(cards).to_have_count(5)
        print("Event feed loss marked counts unavailable, preserved the gallery, and recovered after restart", flush=True)
        ui_edge_states(browser, dashboard, expect)

        expect(page.locator("#overall")).to_have_text("Operational", timeout=45_000)
        sample(docker(*compose, "ps", "-q", "dashboard"))
        photos_loaded(page, expect)
        page.evaluate("window.scrollTo(0, 0)")
        page.screenshot(path=str(output / "dashboard.png"), full_page=True)
        capture_mobile(browser, dashboard, output, expect, errors)
        assert not errors, errors
        browser.close()
    print(f"Dashboard at {dashboard}. Desktop and mobile screenshots in {output}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jpeg", type=Path, required=True, help="known Wolf-positive 800 x 600 JPEG")
    parser.add_argument("--chromium", type=Path, required=True, help="installed Chromium-compatible browser executable")
    parser.add_argument("--playwright-path", type=Path, help="directory with the optional Playwright install")
    parser.add_argument("--output", type=Path, default=ROOT / "services/dashboard/target/review")
    parser.add_argument("--teardown", action="store_true", help="stop and remove the disposable stack after testing")
    args = parser.parse_args()
    if args.playwright_path:
        sys.path.insert(0, str(args.playwright_path.resolve()))
    fixture, chromium = args.jpeg.resolve(), args.chromium.resolve()
    if not fixture.is_file() or not chromium.is_file():
        parser.error("--jpeg and --chromium must be existing files")

    images = (IMAGE, "where-wolf/camera-rust:milestone-3", "where-wolf/event-manager:milestone-3",
              "where-wolf/dashboard:milestone-4")
    for image in images:
        identity, platform = docker("image", "inspect", "--format", "{{.Id}} {{.Os}}/{{.Architecture}}", image).split()
        assert platform == "linux/arm64", (image, platform)
        if image == IMAGE:
            assert identity in ARCHIVE_IMAGE_IDS, identity
        print(f"{image} {platform} {identity}", flush=True)

    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    project = "where-wolf-dashboard-" + uuid.uuid4().hex[:8]
    port = available_port()
    override = output / f"{project}.json"
    override.write_text(json.dumps({"services": {
        "inference": {"ports": ["127.0.0.1:0:8001"]},
        "camera": {"environment": {"CAMERA_MODE": "mock", "CAMERA_MOCK_JPEG": "/tmp/wolf-demo.jpg",
                                   "INFERENCE_TIMEOUT_SECONDS": "45", "CAMERA_EVENT_MAX_AGE_SECONDS": "45"},
                   "volumes": [{"type": "bind", "source": str(fixture), "target": "/tmp/wolf-demo.jpg",
                                "read_only": True}]},
        "event-manager": {"environment": {
            "ALERT_CLASS": "Wolf", "ALERT_MIN_CONFIDENCE": "0.60", "ALERT_CONSECUTIVE_FRAMES": "1",
            "FRAME_MAX_AGE_SECONDS": "45", "TELEGRAM_MODE": "mock", "SPEAKER_MODE": "mock",
            "TELEGRAM_COOLDOWN_SECONDS": "0", "SPEAKER_COOLDOWN_SECONDS": "0"}},
        "dashboard": {"environment": {"DASHBOARD_METRICS_MODE": "mock", "ALERT_CLASS": "Wolf"}},
    }}), encoding="utf-8")
    env_file = output / f"{project}.env"
    env_file.write_text(f"CAMERA_PUBLISHED_PORT=0\nEVENT_PUBLISHED_PORT=0\nDASHBOARD_HOST_BIND=127.0.0.1\nDASHBOARD_PORT={port}\n",
                        encoding="ascii")
    for key in ("CAMERA_PUBLISHED_PORT", "EVENT_PUBLISHED_PORT", "DASHBOARD_HOST_BIND", "DASHBOARD_PORT"):
        os.environ.pop(key, None)
    compose = ("compose", "--project-name", project, "--env-file", str(env_file),
               "-f", str(ROOT / "compose.yaml"), "-f", str(ROOT / "compose.local.yaml"), "-f", str(override))
    (output / "compose-command.txt").write_text("docker " + " ".join(
        f'"{part}"' if " " in part else part for part in compose) + "\n", encoding="utf-8")
    finished = False
    try:
        docker(*compose, "up", "-d", "--no-build")
        exercise(compose, fixture, output, chromium)
        finished = True
    finally:
        if args.teardown or not finished:
            docker(*compose, "down", "-v", "-t", "5")


if __name__ == "__main__":
    main()
