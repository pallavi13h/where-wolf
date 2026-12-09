#!/usr/bin/env python3
"""Export the approved four-image ARM64 release from the local Docker store."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile
import uuid


ROOT = Path(__file__).resolve().parents[2]
OUTPUT = ROOT / "docker-images" / "final"
ARCHIVE = "where-wolf-final-arm64.tar"
MANIFEST = "image-manifest.json"
RELEASE = {
    "where-wolf/detection:0.7.0-wolf-v3-rust-ncnn": (
        "d04a9905d9f469e3fc7ac2b0120e30a87a93df831c59a496ae798c58399ed4c2",
        "457650ac51eb47143036795e183ee569b8ab507557ace0eefafd1a0470774c85",
    ),
    "where-wolf/camera-rust:milestone-3": (
        "80f26a3fb62b2de0110c4d56d0bea7bd222d18c764a9d1017eed0dca0192ba72",
        "9a2eb05c8a5e89495d1dfad5127d9ac9aff3cacaa2404f5269b918710be77e91",
    ),
    "where-wolf/event-manager:milestone-3": (
        "f6655dd20103dff9f61d6810d5a875c9cd03b3e8ba6fe4bccd476cb02b645c46",
        "cd559269443ce6d47afa36d6be4f63ac455018cac3148316870b2552687881c2",
    ),
    "where-wolf/dashboard:milestone-4": (
        "2eb195fb77d16209eabe74b24ddd40e91a53312e34c49b1f90048923f5467df4",
        "6d564f02a1c5a168b3138939b332d9cb63e69e41b66795dd0b467500a0355fba",
    ),
}

FILES = {
    "compose.yaml": "compose.yaml",
    "compose.pi.example.yaml": "compose.pi.example.yaml",
    "compose.audio.yaml": "compose.audio.yaml",
    "compose.telegram.yaml": "compose.telegram.yaml",
    "configure-pi-camera.sh": "infrastructure/raspberry-pi/configure-pi-camera.sh",
    "README.md": "docs/final-deployment.md",
}


def docker_env():
    keys = (
        "PATH", "SYSTEMROOT", "WINDIR", "COMSPEC", "PATHEXT", "USERPROFILE", "HOME",
        "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "TMPDIR", "PROGRAMDATA", "PROGRAMFILES",
        "DOCKER_CONTEXT", "DOCKER_HOST", "DOCKER_CONFIG", "DOCKER_TLS_VERIFY", "DOCKER_CERT_PATH",
    )
    return {key: os.environ[key] for key in keys if key in os.environ}


def docker(*args):
    return subprocess.check_output(["docker", *args], cwd=ROOT, env=docker_env(), text=True, timeout=60).strip()


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def local_images():
    records = {}
    for tag, approved in RELEASE.items():
        image_id, os_name, architecture, size = docker(
            "image", "inspect", "--format", "{{.Id}} {{.Os}} {{.Architecture}} {{.Size}}", tag,
        ).split()
        if (os_name, architecture) != ("linux", "arm64") or image_id not in {"sha256:" + item for item in approved}:
            raise RuntimeError(f"Image differs from the approved Linux ARM64 release: {tag}")
        records[tag] = {
            "tag": tag, "image_id": image_id, "os": os_name, "architecture": architecture,
            "docker_inspect_size_bytes": int(size),
            "docker_disk_usage": docker("image", "ls", "--format", "{{.Size}}", tag),
        }
    return records


def validate_archive(path, records):
    with tarfile.open(path) as archive:
        catalog = json.load(archive.extractfile("manifest.json"))
        tags = [tag for item in catalog for tag in item["RepoTags"]]
        if len(tags) != len(RELEASE) or set(tags) != set(RELEASE):
            raise RuntimeError("The TAR does not contain exactly the four approved image tags")
        layer_sizes = {}
        for item in catalog:
            configuration_bytes = archive.extractfile(item["Config"]).read()
            configuration = json.loads(configuration_bytes)
            actual_sha256 = hashlib.sha256(configuration_bytes).hexdigest()
            if (configuration["os"], configuration["architecture"]) != ("linux", "arm64"):
                raise RuntimeError("The TAR contains a non-Linux-ARM64 image")
            for name in item["Layers"]:
                if name in layer_sizes:
                    continue
                member = archive.getmember(name)
                expected_sha256 = Path(name).name
                with archive.extractfile(member) as stream:
                    blob_sha256 = hashlib.file_digest(stream, "sha256").hexdigest()
                if blob_sha256 != expected_sha256:
                    raise RuntimeError(f"Layer checksum mismatch: {name}")
                layer_sizes[name] = member.size
            for tag in item["RepoTags"]:
                if actual_sha256 != RELEASE[tag][1]:
                    raise RuntimeError(f"Wrong ARM64 image configuration for {tag}: {actual_sha256}")
                records[tag].update({
                    "archive_config_id": "sha256:" + actual_sha256,
                    "archive_layer_bytes_including_shared_layers": sum(layer_sizes[p] for p in item["Layers"]),
                })


def write(path, content):
    path.write_text(content, encoding="utf-8", newline="\n")


def copy_configuration(bundle):
    for name, source in FILES.items():
        write(bundle / name, (ROOT / source).read_text(encoding="utf-8"))
    write(bundle / ".env.example", "COMPOSE_PROJECT_NAME=where-wolf-final\nCOMPOSE_FILE=compose.yaml\n" +
          (ROOT / ".env.example").read_text(encoding="utf-8"))


def write_manifest(bundle, archive, records):
    write(bundle / MANIFEST, json.dumps({
        "archive": ARCHIVE, "archive_size_bytes": archive.stat().st_size, "images": list(records.values()),
    }, indent=2) + "\n")
    files = set(FILES) | {".env.example", MANIFEST, ARCHIVE}
    checksums = {name: digest(bundle / name) for name in sorted(files)}
    write(bundle / "SHA256SUMS", "".join(f"{sha256}  {name}\n" for name, sha256 in checksums.items()))
    return checksums[ARCHIVE]


def refresh_metadata():
    archive = OUTPUT / ARCHIVE
    expected = dict(line.split("  ", 1)[::-1] for line in
                    (OUTPUT / "SHA256SUMS").read_text(encoding="utf-8").splitlines())
    if digest(archive) != expected[ARCHIVE]:
        raise RuntimeError("The existing release archive checksum does not match")
    legacy = OUTPUT / "images.json"
    previous = OUTPUT / MANIFEST if (OUTPUT / MANIFEST).is_file() else legacy
    records = {image["tag"]: image for image in json.loads(previous.read_text(encoding="utf-8"))["images"]}
    if set(records) != set(RELEASE) or any(image["image_id"] not in
            {"sha256:" + digest for digest in RELEASE[tag]} for tag, image in records.items()):
        raise RuntimeError("The existing manifest lists an unexpected image")
    validate_archive(archive, records)
    if {file.name for file in OUTPUT.iterdir()} != set(expected) | {"SHA256SUMS"}:
        raise RuntimeError("The existing release directory contains unexpected files")
    copy_configuration(OUTPUT)
    sha256 = write_manifest(OUTPUT, archive, records)
    legacy.unlink(missing_ok=True)
    print(f"Refreshed {MANIFEST} and deployment files. Existing archive SHA-256 {sha256}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--refresh-metadata", action="store_true", help="verify the existing TAR and refresh the non-secret release files")
    if parser.parse_args().refresh_metadata:
        refresh_metadata()
        return
    if OUTPUT.exists():
        raise SystemExit(f"Release directory already exists: {OUTPUT}")
    records = local_images()
    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    bundle = OUTPUT.with_name("final-stage-" + uuid.uuid4().hex)
    bundle.mkdir()
    try:
        copy_configuration(bundle)
        selected = docker("compose", "--env-file", str(bundle / ".env.example"),
                          "-f", str(bundle / "compose.yaml"), "config", "--images")
        if set(selected.split()) != set(RELEASE):
            raise RuntimeError("The bundled Compose file references different images")

        archive = bundle / ARCHIVE
        subprocess.run(["docker", "image", "save", "--platform=linux/arm64",
                        "--output", str(archive), *RELEASE], cwd=ROOT, env=docker_env(), check=True, timeout=120)
        validate_archive(archive, records)
        sha256 = write_manifest(bundle, archive, records)
        size = archive.stat().st_size
        bundle.rename(OUTPUT)
    finally:
        if bundle.exists():
            for path in bundle.iterdir():
                path.unlink()
            bundle.rmdir()
    print(f"{OUTPUT / ARCHIVE} ({size:,} bytes)\nSHA-256 {sha256}")


if __name__ == "__main__":
    main()
