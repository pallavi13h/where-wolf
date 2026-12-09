#!/usr/bin/env bash
set -euo pipefail

if (($# == 0)); then
    printf 'Usage: bash configure-pi-camera.sh /dev/mediaN /dev/videoN ...\n' >&2
    exit 2
fi

output=compose.camera-devices.yaml
if [[ -e "$output" || -L "$output" ]]; then
    printf '%s already exists. Move it aside before reconfiguring.\n' "$output" >&2
    exit 2
fi

declare -A groups=() seen=()
devices=()
for node in "$@"; do
    if [[ ! "$node" =~ ^/dev/(media[0-9]+|video[0-9]+|v4l-subdev[0-9]+|dma_heap/[A-Za-z0-9_,.-]+|dri/renderD[0-9]+)$ || ! -c "$node" ]]; then
        printf 'Expected a supported camera character device: %s\n' "$node" >&2
        exit 2
    fi
    [[ -z "${seen[$node]+yes}" ]] || continue
    seen["$node"]=1
    devices+=("$node")
    read -r owner group mode < <(stat -Lc '%u %g %a' -- "$node")
    permission=$((8#$mode))
    if (( (permission & 06) == 06 || (owner == 10002 && (permission & 0600) == 0600) )); then
        continue
    fi
    if (( group == 0 || (permission & 060) != 060 )); then
        printf '%s needs read/write access for camera UID 10002 or a dedicated device group. Check its udev rule.\n' "$node" >&2
        exit 2
    fi
    groups["$group"]=1
done

umask 077
(
    set -o noclobber
    printf 'services:\n  camera:\n    devices:\n'
    for node in "${devices[@]}"; do
        printf '      - "%s:%s:rw"\n' "$node" "$node"
    done
    if ((${#groups[@]})); then
        printf '    group_add:\n'
        for group in "${!groups[@]}"; do
            printf '      - "%s"\n' "$group"
        done
    fi
) > "$output"
printf 'Created %s with %s camera devices.\n' "$output" "${#devices[@]}"
