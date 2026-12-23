#!/bin/sh
# Instala Nexora IA para este usuario, sin sudo: así la app puede actualizarse sola.
#   sh instalar.sh            instala
#   sh instalar.sh --quitar   la quita; los ajustes, modelos y clips se quedan
set -eu
here=$(cd "$(dirname "$0")" && pwd)
data="${XDG_DATA_HOME:-$HOME/.local/share}"
app="$HOME/.local/opt/nexora-ia"
menu="$data/applications/nexora-ia.desktop"
icon="$data/icons/hicolor/256x256/apps/nexora-ia.png"

if [ "${1:-}" = "--quitar" ]; then
    rm -f "$app/NexoraIA" "$app/NexoraIA.old" "$menu" "$icon"
    rmdir "$app" 2> /dev/null || true
    echo "Nexora IA se quitó. Tus ajustes y modelos siguen en $data/nexora-ia"
    exit 0
fi

mkdir -p "$app" "$(dirname "$menu")" "$(dirname "$icon")"
# Primero al lado y luego el cambio: funciona también con la app abierta.
cp "$here/NexoraIA" "$app/NexoraIA.new"
chmod +x "$app/NexoraIA.new"
mv -f "$app/NexoraIA.new" "$app/NexoraIA"
cp "$here/nexora.png" "$icon"
cat > "$menu" <<EOF
[Desktop Entry]
Type=Application
Name=Nexora IA
Comment=Editor de clips con IA local
Exec="$app/NexoraIA"
Icon=nexora-ia
Terminal=false
Categories=AudioVideo;Video;AudioVideoEditing;
EOF
echo "Listo: Nexora IA está en el menú de aplicaciones."
