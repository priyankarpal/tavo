#!/bin/sh
set -eu

mkdir -p /etc/apt/keyrings
curl -fsSL "https://priyankarpal.github.io/tavo/tavo.gpg" | tee /etc/apt/keyrings/tavo.gpg > /dev/null
echo "deb [signed-by=/etc/apt/keyrings/tavo.gpg] https://priyankarpal.github.io/tavo stable main" > /etc/apt/sources.list.d/tavo.list
apt-get update
apt-get install -y tavo
