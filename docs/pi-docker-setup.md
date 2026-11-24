# Raspberry Pi Docker Infrastructure Setup

## Overview

This document describes the Docker infrastructure required to deploy Where-Wolf services on a Raspberry Pi.

## Hardware Configuration

| Component | Specification |
|---|---|
| Device | Raspberry Pi 4 Model B Rev 1.5 |
| RAM | 8 GB |
| Architecture | ARM64 (aarch64) |
| Operating System | Debian 13 (Trixie) |
| Storage | 64 GB microSD (approximate) |
| Connectivity | Ethernet |
| Development Machine | Windows |

## Prerequisites

- Raspberry Pi running a 64-bit Debian-based operating system.
- SSH access.
- Internet connectivity during Docker installation.
- Administrative privileges.

## Docker Installation

Execute the installation script on the Raspberry Pi:

```bash
bash infrastructure/raspberry-pi/install-docker.sh
```

## Docker Permissions

Optionally, enable Docker commands without sudo:

```bash
sudo usermod -aG docker $USER
newgrp docker
```

Docker group membership grants root-equivalent privileges and should only be provided to trusted users.

## Docker Network

Create the dedicated Where-Wolf bridge network:

```bash
bash infrastructure/raspberry-pi/setup-network.sh
```

Network name: `where-wolf-net`

This network enables communication between the detection, camera, dashboard and audio services.

## Verification

```bash
sudo docker --version
sudo docker compose version
sudo docker run --rm hello-world
sudo docker network ls
sudo systemctl status docker
```

## Deployment Strategy

Docker images will be built on the Windows development machine targeting Linux ARM64, transferred to the Raspberry Pi over Ethernet using SCP, and loaded locally using Docker.

The detection service will use the YOLO11n model exported in NCNN format.

Internet access is not required for inference once the necessary container images have been deployed.

## References

Official Docker installation documentation:
https://docs.docker.com/engine/install/debian/
