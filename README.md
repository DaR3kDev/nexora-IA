# Nexora IA

Editor de clips con **IA 100 % local**, escrito en Rust con interfaz **gpui**. Toma uno o
varios videos largos, transcribe la voz, deja que una IA local elija los mejores momentos y
genera los clips (horizontal, vertical 9:16 o split 50/50 cámara + juego), y si quieres los
une en un montaje.

- **Sistemas:** Windows, macOS y Linux (X11 y Wayland).
- **CPU:** AMD Ryzen, Intel y Apple Silicon.
- **GPU:** NVIDIA (CUDA/NVENC), AMD Radeon (ROCm/Vulkan, AMF o VAAPI), Intel (Vulkan,
  Quick Sync) y Apple (Metal, VideoToolbox). Sin GPU, todo funciona en la CPU.
- **Gamas:** el perfil se adapta solo, de un equipo de 4 GB de RAM a una GPU de 24 GB.

## Cómo usa poca RAM

| Técnica | Efecto |
|---|---|
| Tres fases separadas: transcribir → analizar con IA → editar | Whisper y el LLM nunca están en memoria a la vez: el pico es el **máximo** de los dos, no la suma |
| Whisper y FFmpeg corren como procesos aparte, uno por bloque | La memoria vuelve al sistema al terminar cada bloque |
| Audio extraído por bloques (5-10 min) directo del video | Nunca se escribe ni se carga el WAV completo |
| Modelos Whisper cuantizados (`q5`) elegidos por RAM/VRAM | `small-q5_1` ≈ 700 MB en lugar de ≈ 1,5 GB |
| `num_ctx` fijo (3-4 K) y `keep_alive: 0` al terminar | Ollama no reserva un KV-cache gigante y libera el modelo al acabar |
| Cortar + reencuadrar en **una sola** pasada de FFmpeg | El video se codifica una vez, no dos, en modo split |
| Montaje con `concat` y copia de streams | RAM constante sin importar cuántos clips se unan |
| Salida de procesos leída con búfer acotado, log en pantalla limitado a 500 líneas | Nada crece sin límite |
| Hilos limitados en gama baja (se deja un núcleo libre) | El equipo no se congela |

## Cómo elige y corta los clips

- **Lee todo lo que se dice.** El texto de cada bloque se reparte en tantas preguntas como
  hagan falta para el contexto del modelo; los clips del bloque se reparten entre ellas. Los
  modelos en la nube, con más contexto, leen el bloque de una vez.
- **Corta en frases completas.** El inicio y el fin que propone la IA se mueven (hasta 8 s) al
  límite de frase o pausa más cercano, sin pasar de la duración máxima.
- **No transcribe dos veces.** Cada bloque transcrito se guarda en `<datos>/transcripts`, solo
  en tu equipo: probar otro formato o retomar un trabajo cancelado reutiliza ese texto. Se
  rehace si cambia el video, el modelo de voz o el idioma, y se conservan los 50 más
  recientes. Puedes borrar la carpeta cuando quieras.

## Perfiles por gama

| Gama | Ejemplo | Whisper | IA (Ollama) | Bloque |
|---|---|---|---|---|
| Baja | 4-8 GB RAM, gráficos integrados | `base-q5_1` / `small-q5_1` (CPU) | `qwen2.5:1.5b` / `qwen2.5:3b` | 5 min |
| Media | Ryzen 5 3400G + 16 GB, GTX 1650 | `small-q5_1` / `medium-q5_0` | `qwen2.5:3b` / `qwen3.5:4b` | 10 min |
| Alta | RTX 4060 8 GB, RX 6700 XT, Arc A750, Mac 16 GB | `large-v3-turbo-q5_0` si Whisper usa la GPU; si no, `medium-q5_0` | `qwen2.5:7b` (NVIDIA, AMD o Mac con 8 GB+) / `qwen3.5:4b` | 10 min |
| Entusiasta | GPU de 12 GB o más, Mac 32 GB+ | igual que Alta | igual que Alta | 10 min |

Ollama usa la tarjeta por su cuenta (CUDA, ROCm o Metal), pero whisper.cpp solo usa la GPU con
la versión CUDA en Windows (NVIDIA) y con Metal en Mac. En AMD, Intel y Linux transcribe con la
CPU, así que se elige un modelo de voz más ligero para que no vaya lento. Si compilaste
whisper.cpp con Vulkan, ROCm o CUDA, define `NEXORA_WHISPER_GPU=1` para usar los modelos de GPU.

El codificador de video se elige probando de verdad el driver (NVENC → AMF/QSV/VAAPI/
VideoToolbox) y, si falla, cae a `libx264`. Si la GPU falla en Whisper u Ollama, se
reintenta en CPU automáticamente.

## Requisitos: se instalan con un botón

En **Equipo y modelos**, el botón **Instalar todo lo que falta** deja el equipo listo; cada
herramienta que falta tiene además su propio botón (**Instalar**, **Iniciar**, **Descargar** o
**Ir a descargar**). Desde la consola: `NexoraIA --install` (o `--install ffmpeg whisper ollama`).

| Herramienta | Windows | macOS | Linux |
|---|---|---|---|
| FFmpeg y FFprobe | `winget install Gyan.FFmpeg` | `brew install ffmpeg` | `pkexec apt-get/dnf/pacman/zypper` (el sistema pide tu contraseña) |
| whisper.cpp | zip oficial: CUDA si hay NVIDIA, si no CPU (y CPU si la de GPU no arranca) | `brew install whisper-cpp` | `tar.gz` oficial |
| Ollama | `winget install Ollama.Ollama` y lo inicia | abre la página de descarga | abre la página de descarga |
| Modelos | se descargan una sola vez a la carpeta de datos | igual | igual |

Lo que no se puede instalar solo (sin `winget`, sin Homebrew, Ollama en macOS/Linux) abre la
página oficial de descarga; después basta pulsar **Volver a revisar**. whisper.cpp se guarda
en `<datos>/bin`, así que no hace falta tocar el `PATH` ni reiniciar.

Las herramientas se buscan en: la variable `NEXORA_<NOMBRE>` (p. ej. `NEXORA_WHISPER_CLI`), la
carpeta `bin/` junto al ejecutable, `<datos>/bin`, el `PATH` y las carpetas donde instalan
`winget` y Homebrew (para encontrar lo recién instalado sin reiniciar la app).

## Actualizar Nexora

Al abrir, Nexora busca una versión nueva en las releases de GitHub del proyecto. Si la hay,
aparece un aviso en la barra lateral y en **Equipo y modelos → Nexora** con el botón
**Actualizar ahora**: descarga la aplicación completa, comprueba su suma SHA-256, reemplaza el
ejecutable y se reinicia. Si algo falla se conserva la versión actual. Ajustes, modelos y
tokens no se tocan.

Para publicar una versión: sube `version` en `Cargo.toml`, crea la etiqueta
`nexora-vX.Y.Z` con ese mismo número y súbela; el workflow compila Windows, macOS y Linux y
adjunta `NexoraIA-<so>-<arq>[.exe]` y su `.sha256` a la release. El repositorio debe ser
público (o definir `NEXORA_UPDATE_REPO` con otro público) para que la app pueda consultarlo.

## Asistente automático (Strands Agents)

La pestaña **Asistente** es un chat con un agente hecho con
[Strands Agents](https://strandsagents.com) (crate `strands`, SDK oficial en Rust). No hace
falta saber cómo funciona la app: se le pide con palabras normales, por ejemplo «haz clips
verticales de 30 segundos con los videos de mi carpeta Descargas», y el agente usa
herramientas que hacen lo mismo que los botones:

| Herramienta | Qué hace |
|---|---|
| `estado_app` | equipo, herramientas instaladas, videos, opciones, IA activa |
| `buscar_videos` / `agregar_videos` / `quitar_videos` | busca en Videos, Descargas, Escritorio o una ruta y llena la lista |
| `configurar_edicion` | formato, cámara, duración, montaje, subtítulos, carpeta de salida |
| `generar_clips` / `cancelar_trabajo` / `estado_trabajo` | lanza, cancela y sigue el trabajo |
| `preparar_modelos` / `abrir_carpeta` | descarga modelos y abre carpetas |

Si un trabajo falla y la casilla «que el asistente me explique» está activa, el asistente
explica el error por sí solo. El agente corre en un único hilo con un runtime tokio mínimo
que solo se crea al primer mensaje, y con Ollama el modelo se descarga de memoria antes de
empezar a transcribir, para que Whisper y la IA nunca ocupen RAM al mismo tiempo.

## Varias IAs: token o Llama local

La pestaña **IA** permite elegir la IA del asistente y del buscador de momentos:

| IA | Qué necesita |
|---|---|
| Llama local (Ollama) — por defecto | nada: instalar Ollama; gratis y privado |
| llama.cpp / LM Studio | dirección del servidor local (`llama-server`, puerto 8080; LM Studio, 1234) |
| Ollama Cloud, OpenAI, Anthropic (Claude), Google Gemini, Groq, OpenRouter, DeepSeek, Mistral | pegar el token y pulsar Guardar |
| Otro compatible con OpenAI | dirección, modelo y token opcional |

Los tokens se guardan en el almacén seguro del sistema (Administrador de credenciales de
Windows, Llavero de macOS, Secret Service en Linux) con el crate `keyring`; nunca en
`settings.json` ni en los registros. Si no hay token guardado se leen las variables
`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, `GROQ_API_KEY`,
`OPENROUTER_API_KEY`, `DEEPSEEK_API_KEY` o `MISTRAL_API_KEY`. «Probar conexión» envía un
mensaje corto para comprobar token y modelo. Con IAs en la nube, la transcripción y los
mensajes del chat se envían a ese servicio; con Ollama o llama.cpp todo queda en el equipo.

Para que el asistente use herramientas con Ollama conviene un modelo con soporte de
herramientas (qwen2.5, qwen3, llama3.1/3.2, mistral).

## Uso

La primera vez, una guía de tres pasos explica qué hace Nexora, instala lo que falta con un
botón y deja elegir entre IA local o en la nube (se puede saltar; `NEXORA_ONBOARDING=1` la
muestra otra vez). Después:

- Arrastra videos o una carpeta a cualquier parte de la ventana (o pulsa «Agregar videos»).
- Mientras trabaja se ve el tiempo restante estimado; al terminar llega un aviso del sistema,
  aunque tengas otra ventana delante.
- Los clips aparecen en «Crear clips», con su título, el video de origen y la
  duración, y botones para verlos, editarlos o abrir su carpeta (el montaje, si lo hay, sale primero).

```powershell
cargo run --release                       # aplicación de escritorio
cargo run --release -- --hardware         # equipo detectado, perfil y herramientas
cargo run --release -- --prepare          # descarga los modelos
cargo run --release -- --process a.mp4 b.mp4 --layout vertical --max-clip 60 --montage
```

Opciones de `--process`: `-o/--output`, `--layout original|horizontal|vertical|split`,
`--camera 1-4`, `--max-clip`, `--montage`, `--subtitles`, `--skills`, `--niche`, `--language`, `--ollama-model`,
`--whisper-model`, `--software-encoder`, `--keep-temp`. Opción general: `--home CARPETA`.

Datos (ajustes, modelos, registros): `%LOCALAPPDATA%\NexoraIA`,
`~/Library/Application Support/NexoraIA` o `~/.local/share/nexora-ia`. Con un archivo
`.portable` junto al ejecutable se usa `./data`. Cada carpeta de salida incluye
`resumen_ia.json` (segmentos y momentos).

## Subtítulos y editor de video

Con «Poner subtítulos» (activado de serie en la app; `--subtitles` en consola) FFmpeg dibuja
lo que se dice en la misma pasada del corte, con la transcripción que ya existe. Necesita un
FFmpeg con libass; si no lo tiene, los clips salen sin subtítulos y el registro lo avisa.

**Editar video** abre un clip (botón «Editar» de la lista, o arrastrándolo) con vista previa y
sonido. Se puede recortar o alargar, cambiar el formato, corregir o agregar textos y sumar
música y un logo. «Guardar video» crea `…_editado.mp4` junto al clip, sin tocar el original.

- Cada clip guarda en `<datos>/edits` cómo se hizo, así que se edita desde el video original.
  Los clips anteriores a esta función se abren tal cual, sin sus textos.
- gpui no trae reproductor: FFmpeg envía los fotogramas y el sonido (crate `rodio`). La vista
  previa y el archivo final usan los mismos filtros. En Linux, compilar necesita `libasound2-dev`.

## Skills

Una skill es una guía escrita que cualquier IA (local o en la nube) sigue al elegir y titular
los clips. En **Skills** se activan, se editan y se crean; viene incluida
`viral-niche-benchmarks`. El campo «Nicho o tema» de «Crear clips» les da contexto. Con una
skill activa, cada clip indica en la lista y en `resumen_ia.json` qué patrón se aplicó y qué
conviene revisar.

- Usan el formato abierto `SKILL.md`, en `<datos>/skills/<nombre>/`.
- «Buscar en GitHub» encuentra repositorios por tema o abre uno por su enlace. Solo se descarga
  el texto, nunca sus programas, y queda apagada hasta que la leas y la actives.
- La IA no busca en internet al crear clips: las referencias de nicho son patrones generales,
  no datos verificados en vivo.
- Un modelo local recibe hasta 3500 caracteres de skills (2500 en gama baja), repartidos entre
  las activas; uno en la nube, 20 000.

## Directos de Kick

**Directos de Kick** trae un directo grabado por su enlace (o elige uno del canal), en la
calidad y el tramo que quieras; 720p pesa como mucho 1,6 GB por hora. «Descargar y sacar clips» sigue
solo hasta el final.

También se puede **seguir a streamers**: cada 10 minutos Nexora mira si alguno terminó un
directo, lo descarga y saca los clips en segundo plano, de uno en uno y sin interrumpir el
trabajo del usuario. Tiene que estar abierta (puede estar minimizada); al abrirla recupera
hasta 3 directos por canal. Los clips quedan en `Directos de Kick/<directo>/`.

- Si la descarga se corta o cierras Nexora, sigue donde iba; un directo ya descargado no se
  baja otra vez. Si fallan los clips, lo intenta hasta 3 veces.
- Antes de descargar comprueba el espacio: por un momento hace falta el doble de lo que pesa.
- Mientras trabaja, el equipo no se suspende. Solo se abre una ventana por carpeta de datos.
- Habla directamente con Kick, sin páginas de descarga ni programas extra. Kick no documenta
  esas direcciones: si las cambia, hay que actualizar `video/kick.rs`.
- No sirve para directos en curso ni solo para suscriptores.
- Descarga solo directos tuyos o de quien te haya dado permiso.

## Redes sociales

**Redes** vincula YouTube, TikTok, Instagram y X y publica un video en varias a la vez. La IA
puede escribir el título, la descripción y los hashtags con lo que se dice en el clip. Nada se
publica sin pulsar el botón.

Cada red exige una app propia de desarrollador; la página explica los pasos de cada una.

| Red | Cómo llega el video | Límites de la red |
|---|---|---|
| YouTube | en privado, oculto o público | queda en privado hasta que Google verifique el proyecto |
| TikTok | borrador en el buzón; se termina en el celular | la app necesita aprobación (o modo Sandbox) |
| Instagram | Reel público | cuenta profesional unida a una página de Facebook; hasta 300 MB |
| X | publicación pública | X cobra por cada una |

Sin vincular nada, «Subir a mano» abre la web de la red y la carpeta del video. El permiso se
da en el navegador (OAuth con PKCE, retorno a `http://127.0.0.1:8934/callback/`): Nexora nunca
ve la contraseña. Claves y tokens van al almacén seguro del sistema.

## Arquitectura

Tomada de LongshotLauncher: un paquete binario en la raíz con un módulo por
funcionalidad, y la interfaz en un crate aparte (`ui/`) para que cambiar la lógica no
recompile las vistas.

```
.
├── Cargo.toml            # workspace (miembro: ui) + paquete nexora-ia (bin NexoraIA)
├── rust-toolchain.toml   # versión fija de Rust
├── AGENTS.md             # reglas de estructura del proyecto
├── build.rs              # Windows: información de versión en el .exe
├── ui/                   # crate nexora-ui: SOLO vistas gpui y estado de vista
│   └── src/
│       ├── lib.rs        # run(), Bindings, Ui
│       ├── window.rs     # ventana, pestañas, canal de actualizaciones entre hilos
│       ├── state.rs      # AppState / Action (sin tipos gpui)
│       ├── studio.rs     # pestaña Crear clips
│       ├── editor.rs     # pestaña Editar video
│       ├── skills.rs     # pestaña Skills
│       ├── kick.rs       # pestaña Directos de Kick
│       ├── social.rs     # pestaña Redes
│       ├── setup.rs      # pestaña Equipo y modelos
│       ├── assistant.rs  # pestaña Asistente (chat)
│       ├── providers.rs  # pestaña IA (proveedores y tokens)
│       ├── input.rs (+ input/area.rs)  # campos de texto (adaptado de gpui examples/input.rs, Apache-2.0)
│       ├── widgets.rs    # botones, selectores, casillas, barra de progreso
│       └── theme.rs
└── src/
    ├── main.rs                 # argumentos, ventana o modo consola, llamada a cada bind
    ├── app/                    # unión entre la ventana y la lógica
    │   ├── session.rs          # estado compartido UI ↔ hilos (Arc<Mutex>, guard())
    │   ├── studio.rs           # bind de Crear clips: videos, opciones, lanzar/cancelar
    │   ├── editor.rs           # bind de Editar video: abrir, vista previa, exportar
    │   ├── skills.rs           # bind de Skills
    │   ├── kick.rs (+ kick/watch.rs)  # bind de Kick y vigilancia de streamers
    │   ├── social.rs           # bind de Redes: vincular, escribir con IA, publicar
    │   ├── setup.rs            # bind de Equipo: detección, herramientas, preparar modelos
    │   └── cli.rs              # --hardware, --prepare, --process
    ├── ai/                     # todo lo de IA
    │   ├── whisper.rs          # transcripción con whisper.cpp
    │   ├── models.rs           # catálogo y descarga de modelos Whisper
    │   ├── llm.rs              # Ollama y búsqueda de momentos (local o proveedor)
    │   ├── moments.rs          # prompt, extracción y normalización de momentos
    │   ├── skills.rs (+ skills/github.rs)  # guías para la IA y descarga de GitHub
    │   ├── providers.rs (+ providers/catalog.rs)   # IAs disponibles y modelos Strands
    │   └── assistant.rs (+ assistant/tools.rs, tests.rs)  # agente Strands
    ├── video/                  # edición
    │   ├── media.rs (+ media/encoder.rs)  # FFmpeg/FFprobe, codificador por hardware
    │   ├── editor.rs           # cortes, formatos, split 50/50, montaje
    │   ├── subtitles.rs        # subtítulos ASS
    │   ├── compose.rs          # clip en edición: filtros de vista previa y exportación
    │   ├── player.rs           # reproducción de la vista previa
    │   ├── recipe.rs           # cómo se hizo cada clip
    │   ├── kick.rs             # directos grabados de Kick
    │   └── pipeline.rs (+ pipeline/preflight, transcription, analysis, editing, report)
    ├── social/                 # redes: oauth, cuentas, youtube, tiktok, instagram, x
    ├── system/                 # el equipo
    │   ├── hardware.rs (+ hardware/windows.rs, linux.rs, macos.rs)
    │   └── profile.rs          # perfil adaptativo por gama
    └── infra/                  # utilidades de base
        ├── home.rs             # carpeta de datos y ajustes JSON
        ├── diagnostics.rs      # registro con rotación a 1 MiB
        ├── fsx.rs              # escritura atómica, nombres de archivo seguros
        ├── process.rs          # búsqueda y ejecución de herramientas (cancelable)
        └── secrets.rs          # tokens en el almacén seguro del sistema
```

Sin runtime async en la app: el trabajo pesado va en `std::thread` y vuelve a la interfaz con
`Ui::update` (el equivalente gpui de `upgrade_in_event_loop`). Errores con `anyhow`. La única excepción es el
asistente: Strands es async, así que su hilo usa un runtime tokio de un solo hilo creado
bajo demanda.

## Desarrollo

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all
```
