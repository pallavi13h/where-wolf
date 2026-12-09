"""Export the verified camera, event manager and V3 ARM64 images and Compose configuration."""

import argparse
import hashlib
import json
import shutil
import subprocess
import tarfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
IMAGES = ("where-wolf/detection:0.7.0-wolf-v3-rust-ncnn",
          "where-wolf/camera-rust:milestone-3", "where-wolf/event-manager:milestone-3")
V3_IDS = {
    "sha256:d04a9905d9f469e3fc7ac2b0120e30a87a93df831c59a496ae798c58399ed4c2",
    "sha256:457650ac51eb47143036795e183ee569b8ab507557ace0eefafd1a0470774c85",
}
SUPPORT = ("compose.yaml", "compose.local.yaml", "compose.audio.yaml", "compose.telegram.yaml",
           "compose.pi.example.yaml", ".env.example", "docs/milestones-2-3.md")


def validate_archive(path):
    with tarfile.open(path) as archive:
        manifest = json.load(archive.extractfile("manifest.json"))
        tags = {tag for image in manifest for tag in image["RepoTags"]}
        if tags != set(IMAGES):
            raise RuntimeError(f"Unexpected image tags in archive: {tags}")
        for image in manifest:
            config = json.load(archive.extractfile(image["Config"]))
            if (config["os"], config["architecture"]) != ("linux", "arm64"):
                raise RuntimeError(f"Unexpected image platform for {image['RepoTags']}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "docker-images" / "milestone-3",
                        help="new directory for the image TAR, checksum and deployment files")
    output = parser.parse_args().output.resolve()
    compose_images = subprocess.check_output(
        ["docker", "compose", "-f", str(ROOT / "compose.yaml"), "config", "--images"],
        text=True,
    )
    if set(compose_images.split()) != set(IMAGES):
        raise RuntimeError("The root Compose file must match the three images in the Milestone 3 bundle")
    for image in IMAGES:
        identity, platform = subprocess.check_output(
            ["docker", "image", "inspect", "--format", "{{.Id}} {{.Os}}/{{.Architecture}}", image],
            text=True,
        ).split()
        if platform != "linux/arm64" or (image == IMAGES[0] and identity not in V3_IDS):
            raise RuntimeError(f"Unexpected image identity or platform for {image}")

    output.mkdir(parents=True, exist_ok=False)
    archive = output / "where-wolf-milestone-3-arm64.tar"
    temporary = output / (archive.name + ".partial")
    try:
        subprocess.run(["docker", "image", "save", "--platform=linux/arm64",
                        "--output", str(temporary), *IMAGES], check=True)
        validate_archive(temporary)
        with temporary.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        temporary.rename(archive)
    except Exception:
        temporary.unlink(missing_ok=True)
        output.rmdir()
        raise
    archive.with_suffix(".tar.sha256").write_text(f"{digest}  {archive.name}\n", encoding="ascii", newline="\n")
    for file in SUPPORT:
        shutil.copyfile(ROOT / file, output / Path(file).name)
    print(f"{archive} ({archive.stat().st_size:,} bytes)\nSHA-256 {digest}")


if __name__ == "__main__":
    main()
