# Publicar una versión

[← Volver al README](../README.md)

1. En una rama, sube `version` en `Cargo.toml` y en `ui/Cargo.toml` (el CI exige que coincidan), pon
   ese número en `CHANGELOG.md` a lo que estaba «Sin publicar» y llévala a `developer`.
2. Pasa `developer` a `main` con un pull request.
3. En `main`, crea la etiqueta `nexora-vX.Y.Z` con ese mismo número y súbela.
4. Ejecuta `git firmar X.Y.Z`: espera a que se publique, la firma y sube las firmas. Hasta entonces la app no la ofrece
   como actualización.

Para subirlas usa [GitHub CLI](https://cli.github.com), con la sesión iniciada una vez (`gh auth login`). Sin él, deja las
firmas en `dist/` para arrastrarlas a la versión en GitHub.

La firma usa una clave que solo está en el equipo de quien publica (`~/.nexora-firma/clave.pem`), así que entrar en la
cuenta de GitHub no basta para colar otro programa. Guarda una copia en otro sitio: si se pierde, las apps ya
instaladas no aceptarán más actualizaciones. En un equipo nuevo, copia la clave y activa la orden con
`git config alias.firmar '!sh packaging/firmar.sh'`.

`release.yml` comprueba que la etiqueta coincida y salga de `main`, repite las pruebas, compila Windows, macOS y Linux y
adjunta `NexoraIA-<so>-<arq>[.exe]` y su `.sha256` a la release, con la bienvenida y las descargas de `.github/release.sh` y lo que dice `CHANGELOG.md` de esa versión. El repositorio debe ser
público (o definir `NEXORA_UPDATE_REPO` con otro público) para que la app pueda consultarlo.

## Instaladores

Los arma el CI con lo que hay en `packaging/`: Inno Setup en Windows, un `.dmg` en macOS y un `.tar.gz` en Linux.
Instalan para el usuario, sin administrador, para que la app pueda actualizarse sola.
