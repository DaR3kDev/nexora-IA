#!/bin/sh
# Escribe la página de una versión en GitHub: bienvenida, descargas y lo que cuenta CHANGELOG.md.
# Uso: sh .github/release.sh 0.2.0
# GitHub respeta aquí cada salto de línea: los párrafos van en una sola.
# La app muestra solo lo que va después de «## Novedades» (src/app/updater.rs).
set -eu
cd "$(dirname "$0")/.."
version=${1:?Falta la versión, por ejemplo: sh .github/release.sh 0.2.0}
notes=$(sh .github/notes.sh "$version")
repo=https://github.com/DaR3kDev/nexora-IA
files="$repo/releases/download/nexora-v$version"
cat <<EOF
## 👋 ¡Te damos la bienvenida a Nexora IA $version!

Nexora escucha tus videos largos, encuentra los mejores momentos y los corta con subtítulos. Es gratis, y con la IA local tus videos no salen de tu equipo.

### 🎬 Para empezar, descarga el instalador de tu sistema

- 🪟 [**Descargar para Windows**]($files/NexoraIA-instalador-windows-x86_64.exe): ábrelo y listo.
- 🍎 [**Descargar para macOS (Apple Silicon)**]($files/NexoraIA-instalador-macos-aarch64.dmg): arrastra la app a Aplicaciones.
- 🐧 [**Descargar para Linux**]($files/NexoraIA-instalador-linux-x86_64.tar.gz): descomprime y ejecuta \`sh instalar.sh\`.

Windows y macOS avisan la primera vez que se abre, porque todavía no lleva un certificado de pago.
[Cómo empezar]($repo#instalar-y-empezar)

De la lista de archivos de abajo solo necesitas el instalador: los demás los usa Nexora para actualizarse sola.

## Novedades

$notes

---

¿Algo no funciona o tienes una idea? [Cuéntanoslo]($repo/issues). ¡Gracias por probar Nexora! 🧡
EOF
