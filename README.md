<h1 align="center">
  <img src="assets/nexora.png" width="144" alt=""><br>
  Nexora IA
</h1>

<p align="center"><strong>Saca los mejores clips de tus directos con una IA que corre en tu propio equipo.</strong></p>

<p align="center">
  <a href="https://github.com/DaR3kDev/nexora-IA/releases/latest"><strong>Descargar</strong></a> ·
  <a href="#instalar-y-empezar">Instalar y empezar</a> ·
  <a href="#dentro-de-nexora">Dentro de Nexora</a> ·
  <a href="#actualizaciones-y-archivos">Actualizaciones y archivos</a> ·
  <a href="#desarrollo">Desarrollo</a> ·
  <a href="CHANGELOG.md">Cambios</a>
</p>

![Crear clips: la lista de videos, los cuatro formatos y la vista previa del formato dividido](docs/images/crear-clips.png)

Nexora escucha tus videos largos, encuentra los momentos que valen la pena y los corta con subtítulos, en horizontal,
vertical o con la cámara arriba y el juego abajo. Es gratis, y con la IA local tus videos no salen de tu equipo.

## Instalar y empezar

| Windows | macOS (Apple Silicon) | Linux |
| --- | --- | --- |
| [Descarga el instalador](https://github.com/DaR3kDev/nexora-IA/releases/latest/download/NexoraIA-instalador-windows-x86_64.exe) y ábrelo. | [Descarga el `.dmg`](https://github.com/DaR3kDev/nexora-IA/releases/latest/download/NexoraIA-instalador-macos-aarch64.dmg) y arrastra la app a **Aplicaciones**. | [Descarga el `.tar.gz`](https://github.com/DaR3kDev/nexora-IA/releases/latest/download/NexoraIA-instalador-linux-x86_64.tar.gz), descomprímelo y ejecuta `sh instalar.sh`. |

No pide permisos de administrador. Todavía no lleva un certificado de pago, así que Windows y macOS avisan la primera vez
que se abre. En Linux, `sh instalar.sh --quitar` la quita.

1. Abre Nexora y pulsa **Instalar todo lo que falta**: prepara FFmpeg, whisper.cpp y Ollama, y descarga los modelos que
   van bien con tu equipo. Lo que no pueda instalar solo, te lleva a su página de descarga.
2. Arrastra tus videos a la ventana, o trae un directo de Kick por su enlace.
3. Elige el formato y pulsa **Generar clips**. Antes de cortar puedes ver los momentos, quitar los que no quieras y
   ajustar su inicio y su fin.

Funciona desde equipos con 4 GB de RAM y sin tarjeta gráfica, y aprovecha las de NVIDIA, AMD, Intel y Apple.
[Qué usa Nexora en cada equipo](docs/equipo.md)

## Dentro de Nexora

| Dónde | Qué puedes hacer |
| --- | --- |
| **Crear clips** | Elegir formato, duración, calidad y diseño de los subtítulos. **Encontrar la cámara** la busca sola en tu video. [Cómo se usa](docs/uso.md) |
| **Directos de Kick** | Traer un directo por su enlace, o seguir a un streamer para que sus clips se hagan solos al terminar. [Directos de Kick](docs/kick.md) |
| **Editar video** | Recortar, corregir textos y añadir música o tu logo, viendo el resultado. [Subtítulos y editor](docs/uso.md#subtítulos-y-editor-de-video) |
| **Mis clips** | Buscar cualquier clip que hayas hecho por su título, su video o lo que se dice. |
| **Redes** | Publicar en YouTube, TikTok, Instagram y X. Nada se publica sin que pulses el botón. [Redes sociales](docs/redes.md) |
| **Asistente** | Pedirle las cosas con tus palabras: «haz clips verticales de 30 segundos con mis videos de Descargas». [La IA y el asistente](docs/ia.md) |
| **Skills** | Darle a la IA guías para elegir y titular los clips según tu tema. [Skills](docs/uso.md#skills) |
| **IA** | Seguir con la IA local, gratis y privada, o usar una en la nube con tu token, viendo lo que gastas. [Elegir la IA](docs/ia.md#elegir-la-ia) |
| **Equipo y modelos** | Ver qué detectó Nexora en tu equipo, instalar lo que falta y buscar actualizaciones. [Equipo y modelos](docs/equipo.md) |

![Editar video: la vista previa junto a los controles de recorte, formato y subtítulos](docs/images/editar-video.png)

### Privacidad

Con la IA local, la voz y el texto se analizan en tu equipo. Si eliges una IA en la nube, se le envía la transcripción,
nunca el video. Los tokens y las claves se guardan en el almacén seguro del sistema.

![IA: las que corren en tu equipo y las que están en la nube](docs/images/ia.png)

## Actualizaciones y archivos

Al abrir, Nexora busca una versión nueva en las releases de GitHub del proyecto. Si la hay,
aparece un aviso en la barra lateral y en **Equipo y modelos → Nexora** con el botón
**Actualizar ahora**: descarga la aplicación completa, comprueba su suma SHA-256 y su firma, reemplaza el
ejecutable y se reinicia. Si algo falla se conserva la versión actual. Ajustes, modelos y
tokens no se tocan.

Los ajustes, los modelos y los registros están en:

| Sistema | Carpeta |
| --- | --- |
| Windows | `%LOCALAPPDATA%\NexoraIA` |
| macOS | `~/Library/Application Support/NexoraIA` |
| Linux | `~/.local/share/nexora-ia` |

Para llevarla en una USB, pon un archivo vacío llamado `.portable` junto al ejecutable: todo se guardará en la carpeta
`data`, a su lado. Los clips se guardan junto a cada video, o en la carpeta que elijas.

## Desarrollo

Nexora está hecha en Rust, con la interfaz en [gpui](https://www.gpui.rs).

```sh
git clone https://github.com/DaR3kDev/nexora-IA.git
cd nexora-IA
cargo run --release
```

- [Compilar, comprobar y subir cambios](docs/desarrollo.md), con la arquitectura del proyecto.
- [Publicar una versión](docs/publicar.md).
- [Guía del repositorio](AGENTS.md): dónde va cada cosa.

## Licencia

[MIT](LICENSE): cualquiera puede usar, copiar, cambiar y vender el código, siempre que conserve el aviso de autoría.
FFmpeg, whisper.cpp, Ollama y los modelos tienen cada uno su propia licencia.
