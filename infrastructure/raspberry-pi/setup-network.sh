#!/bin/bash

set -euo pipefail

NETWORK_NAME="where-wolf-net"

if sudo docker network inspect "$NETWORK_NAME" >/dev/null 2>&1; then

    echo "Network $NETWORK_NAME already exists."

else

    echo "Creating Docker network..."

    sudo docker network create \
        --driver bridge \
        "$NETWORK_NAME"

fi

sudo docker network ls
