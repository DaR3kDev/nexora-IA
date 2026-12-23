#!/bin/sh
# Un .tar.gz con la app y su instalador. Uso: sh packaging/linux.sh x86_64
set -eu
work=$(mktemp -d)
folder="$work/NexoraIA"
mkdir -p "$folder" dist
cp target/release/NexoraIA assets/nexora.png packaging/instalar.sh "$folder/"
chmod +x "$folder/NexoraIA" "$folder/instalar.sh"
tar -czf "dist/NexoraIA-instalador-linux-$1.tar.gz" -C "$work" NexoraIA
rm -rf "$work"
