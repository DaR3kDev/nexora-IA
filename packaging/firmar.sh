#!/bin/sh
# Firma una versión y sube las firmas a GitHub: sin ellas, la app no la ofrece como actualización.
#   git firmar 0.2.0      firma esa versión; si aún se está publicando, espera
#   git firmar --clave    crea la clave, solo la primera vez
# La clave privada vive en este equipo y nunca se sube: ni al repositorio ni a GitHub. Así, quien
# entrara en la cuenta de GitHub no podría hacer pasar otro programa por una actualización.
set -eu
cd "$(dirname "$0")/.."
key="${NEXORA_SIGN_KEY:-$HOME/.nexora-firma/clave.pem}"

if [ "${1:-}" = "--clave" ]; then
    if [ -e "$key" ]; then
        echo "Ya hay una clave en $key; no se toca." >&2
        exit 1
    fi
    mkdir -p "$(dirname "$key")"
    (umask 077 && openssl genpkey -algorithm ed25519 -out "$key")
    # Los últimos 32 bytes son la clave pública.
    openssl pkey -in "$key" -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n' > packaging/firma.pub
    echo "Clave creada en $key"
    echo "Guarda una copia fuera de este equipo: sin ella no se puede volver a actualizar la app."
    exit 0
fi

version=${1:?Falta la versión, por ejemplo: git firmar 0.2.0}
public=$(openssl pkey -in "$key" -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n')
if [ "$public" != "$(tr -d '\r\n' < packaging/firma.pub)" ]; then
    echo "La clave de $key no es la de packaging/firma.pub" >&2
    exit 1
fi
repo="${NEXORA_UPDATE_REPO:-DaR3kDev/nexora-IA}"
from="${NEXORA_SIGN_FROM:-https://github.com/$repo/releases/download/nexora-v$version}"
out="dist/firmas-$version"

# Las sube GitHub CLI con la sesión de quien publica. Recién instalado, aún no está en el PATH.
gh=$(command -v gh || true)
if [ -z "$gh" ] && [ -x "/c/Program Files/GitHub CLI/gh.exe" ]; then
    gh="/c/Program Files/GitHub CLI/gh.exe"
fi
if [ -n "${NEXORA_SIGN_FROM:-}" ]; then
    gh="" # una prueba: no se sube nada
elif [ -n "$gh" ] && ! "$gh" auth status --hostname github.com > /dev/null 2>&1; then
    echo "Falta iniciar sesión en GitHub: gh auth login" >&2
    exit 1
fi

tries=0
until curl -fsSL -o /dev/null "$from/NexoraIA-windows-x86_64.exe.sha256" 2> /dev/null; do
    [ "$tries" -gt 0 ] || echo "La versión $version aún no está publicada. Espero hasta 3 horas; Ctrl+C para dejarlo."
    tries=$((tries + 1))
    if [ "$tries" -gt 180 ]; then
        echo "La versión $version no se publicó; mira si falló en https://github.com/$repo/actions" >&2
        exit 1
    fi
    sleep 60
done
mkdir -p "$out"
message=$(mktemp)
trap 'rm -f "$message"' EXIT
for name in NexoraIA-windows-x86_64.exe NexoraIA-macos-aarch64 NexoraIA-linux-x86_64; do
    sum=$(curl -fsSL "$from/$name.sha256" | cut -c1-64)
    case "$sum" in
        *[!0-9a-f]* | "") echo "La suma de $name no se entiende" >&2; exit 1 ;;
    esac
    # Lo mismo que arma src/app/updater.rs: la firma vale solo para esa versión y ese sistema.
    printf 'nexora-v%s %s %s' "$version" "$sum" "$name" > "$message"
    openssl pkeyutl -sign -rawin -inkey "$key" -in "$message" -out "$out/$name.sig"
    echo "Firmado: $name"
done
if [ -n "$gh" ]; then
    "$gh" release upload "nexora-v$version" "$out"/*.sig --clobber --repo "$repo"
    echo "Firmas subidas: la app ya ofrece la versión $version."
    exit 0
fi
echo "Arrastra los tres archivos de $out a la versión: https://github.com/$repo/releases/edit/nexora-v$version"
