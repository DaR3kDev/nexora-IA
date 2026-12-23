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
- Cada pregunta lleva además lo que se dijo justo antes del tramo.
- **Corta en frases completas.** El inicio y el fin que propone la IA se mueven (hasta 8 s) al
  límite de frase o pausa más cercano, sin pasar de la duración máxima.
- **No transcribe dos veces.** Cada bloque transcrito se guarda en `<datos>/transcripts`, solo
  en tu equipo: probar otro formato o retomar un trabajo cancelado reutiliza ese texto. Se
  rehace si cambia el video, el modelo de voz o el idioma, y se conservan los 50 más
  recientes. Puedes borrar la carpeta cuando quieras.

## Perfiles por gama

| Gama | Ejemplo | Whisper | IA (Ollama) | Bloque |
|---|---|---|---|---|
| De entrada | 4-6 GB RAM, sin tarjeta gráfica | `base-q5_1` (CPU) | `qwen2.5:1.5b` | 5 min |
| Baja | 8 GB RAM, gráficos integrados | `small-q5_1` (CPU) | `qwen2.5:3b` | 5 min |
| Media | Ryzen 5 3400G + 16 GB, GTX 1650 | `small-q5_1` / `medium-q5_0` | `qwen2.5:3b` / `qwen3.5:4b` | 10 min |
| Alta | RTX 4060 8 GB, RX 6700 XT, Arc A750, Mac 16 GB | `large-v3-turbo-q5_0` si Whisper usa la GPU; si no, `medium-q5_0` | `qwen2.5:7b` (tarjeta de 8 GB+ o Mac) / `qwen3.5:4b` | 10 min |
| Ultra | GPU de 12 GB o más, Mac 32 GB+ | igual que Alta | `qwen2.5:14b` con 16 GB de VRAM o Mac de 32 GB; si no, `qwen2.5:7b` | 10 min |

Antes de cada trabajo se mira la RAM libre. Si la IA o la voz usan la RAM (sin tarjeta gráfica) y
no caben, se usa un modelo más ligero de los que ya tienes; si no hay otro, el registro avisa de
cuánta memoria falta. Si falta el modelo recomendado se usa el mejor de los instalados. Un modelo
elegido a mano nunca se cambia. Al cortar, las tarjetas NVIDIA también leen el video (40 % menos de procesador), y en Windows
Whisper y FFmpeg ceden el procesador a lo que estés haciendo.

Ollama usa la tarjeta por su cuenta (CUDA, ROCm o Metal), pero las versiones de
whisper.cpp solo usan CUDA en Windows (NVIDIA) y Metal en Mac. Con AMD, Intel y gráficos
integrados en Windows, Nexora une whisper.cpp con el motor Vulkan que trae Ollama, sin descargar
nada (carpeta `bin/vulkan`). La primera vez transcribe 28 segundos con la gráfica y con el
procesador, y solo usa la gráfica si es más rápida y entiende lo mismo. En Linux, o si la prueba
sale mal, transcribe la CPU con un modelo más ligero. Ollama no usa los gráficos integrados por
su cuenta. `NEXORA_VULKAN=1` prueba Vulkan también con NVIDIA. Si compilaste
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

## Instalar Nexora

En cada versión publicada hay un instalador por sistema:

| Sistema | Archivo | Cómo |
|---|---|---|
| Windows | `NexoraIA-instalador-windows-x86_64.exe` | ábrelo; no pide permisos de administrador |
| macOS (Apple Silicon) | `NexoraIA-instalador-macos-aarch64.dmg` | arrastra la app a **Aplicaciones** |
| Linux | `NexoraIA-instalador-linux-x86_64.tar.gz` | descomprime y ejecuta `sh instalar.sh` (`--quitar` para quitarla) |

Todavía no llevan un certificado de pago, así que Windows y macOS avisan la primera vez que se abren. También se puede
usar el ejecutable suelto. Los instaladores se arman con lo que hay en `packaging/`.

## Actualizar Nexora

Al abrir, Nexora busca una versión nueva en las releases de GitHub del proyecto. Si la hay,
aparece un aviso en la barra lateral y en **Equipo y modelos → Nexora** con el botón
**Actualizar ahora**: descarga la aplicación completa, comprueba su suma SHA-256 y su firma, reemplaza el
ejecutable y se reinicia. Si algo falla se conserva la versión actual. Ajustes, modelos y
tokens no se tocan.

Para publicar una versión:

1. En una rama, sube `version` en `Cargo.toml` y en `ui/Cargo.toml` (el CI exige que coincidan), pon
   ese número en `CHANGELOG.md` a lo que estaba «Sin publicar» y llévala a `developer`.
2. Pasa `developer` a `main` con un pull request.
3. En `main`, crea la etiqueta `nexora-vX.Y.Z` con ese mismo número y súbela.
4. Cuando esté publicada, firma con `git firmar X.Y.Z` y arrastra los tres archivos `.sig` a la versión en GitHub.
   Hasta entonces la app no la ofrece como actualización.

La firma usa una clave que solo está en el equipo de quien publica (`~/.nexora-firma/clave.pem`), así que entrar en la
cuenta de GitHub no basta para colar otro programa. Guarda una copia en otro sitio: si se pierde, las apps ya
instaladas no aceptarán más actualizaciones. En un equipo nuevo, copia la clave y activa la orden con
`git config alias.firmar '!sh packaging/firmar.sh'`.

`release.yml` comprueba que la etiqueta coincida y salga de `main`, repite las pruebas, compila Windows, macOS y Linux y
adjunta `NexoraIA-<so>-<arq>[.exe]` y su `.sha256` a la release, con lo que dice `CHANGELOG.md` de esa versión. El repositorio debe ser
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
| llama.cpp / LM Studio | tener abierto `llama-server` (puerto 8080) o LM Studio (1234); se detecta solo |
| Ollama Cloud, OpenAI, Anthropic (Claude), Google Gemini, Groq, OpenRouter, DeepSeek, Mistral | pegar el token y pulsar Guardar |
| Otro compatible con OpenAI | dirección, modelo y token opcional |

El modelo se elige en una lista desplegable con todos los que ofrece cada IA, marcados como
«Gratis» o «De pago», con el precio aproximado de analizar un directo de 2 horas y el más
barato señalado. Los precios salen de la lista pública de models.dev, una vez al día.

En «Llama local (Ollama)» aparece además el catálogo completo de modelos locales de
ollama.com: al pulsar uno se ven todas sus versiones, lo que pesan y si caben en el equipo, y
se descargan con un botón. El catálogo se guarda un día en la carpeta de datos.

En **IA → Uso** se ven los tokens de cada día, por modelo y por tarea, y el gasto estimado del
mes frente a un límite opcional que pone el usuario (solo avisa, no corta la IA). Las cifras son
las que informa cada IA en sus respuestas; se guardan por día en `uso.json`, en la carpeta de
datos, sin el texto de las consultas. No es la cuota del plan: los servicios no la dan con un token.

Los tokens se guardan en el almacén seguro del sistema (Administrador de credenciales de
Windows, Llavero de macOS, Secret Service en Linux) con el crate `keyring`; nunca en
`settings.json` ni en los registros. Si no hay token guardado se leen las variables
`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, `GROQ_API_KEY`,
`OPENROUTER_API_KEY`, `DEEPSEEK_API_KEY` o `MISTRAL_API_KEY`. «Probar conexión» envía un
mensaje corto para comprobar token y modelo. Con IAs en la nube, la transcripción y los
mensajes del chat se envían a ese servicio; con Ollama o llama.cpp todo queda en el equipo.

Ollama abre los modelos con 4096 tokens cuando se usan desde un chat y descarta sin avisar lo que no
cabe. Para dar más sitio al asistente (de 6 a 16 mil, según el equipo) Nexora crea una variante
`nexora-<modelo>`, que comparte los archivos del original y no ocupa más disco. Se ve con
`ollama list`; si se borra, se vuelve a crear.

Para que el asistente use herramientas con Ollama conviene un modelo con soporte de
herramientas (qwen2.5, qwen3, llama3.1/3.2, mistral).

## Uso

La primera vez, una guía de tres pasos explica qué hace Nexora, instala lo que falta con un
botón y deja elegir entre IA local o en la nube (se puede saltar; `NEXORA_ONBOARDING=1` la
muestra otra vez). Después:

- Arrastra videos o una carpeta a cualquier parte de la ventana (o pulsa «Agregar videos»).
- «Forma del video» enseña tu primer video en cada formato, hecho con los mismos filtros que
  los clips, para elegir viéndolo.
- En «Dividido», si tu cámara no está justo en una esquina, elige «Marcarla…» y arrastra sobre tu
  video para señalarla. También se puede en «Editar video».
- Los subtítulos siguen la voz palabra por palabra. En «Crear clips» y «Editar video» se elige un
  diseño (Viral, Caja, Impacto, Karaoke, Neón, Cine, Clásico) o se cambia la tipografía, los
  colores, el borde y el movimiento. «Usar la mía…» acepta archivos `.ttf`, `.otf` y `.ttc`. En la
  consola: `--subtitle-style viral`. El tiempo de cada palabra lo da Whisper (`-dtw`); los clips
  hechos con versiones anteriores lo reparten por letras.
- Los avisos salen arriba a la derecha, en cualquier página. Lo que salió bien se va solo;
  los fallos y lo que falta se quedan hasta que los cierres (`Esc`) y traen el botón que
  los resuelve o el detalle para copiarlo.
- Cada descarga dice cuánto lleva, la velocidad y el tiempo que queda, y se puede cancelar (menos la
  de una actualización). Al pie de la barra lateral se sigue desde cualquier página; un clic lleva a ella.
- Mientras trabaja se ve el tiempo restante estimado; al terminar llega un aviso del sistema,
  aunque tengas otra ventana delante.
- Los diálogos del juego no se confunden con lo que dices tú: si el juego habla en otro idioma,
  Nexora lo detecta cada 5 segundos y no usa esas frases para elegir. Un momento donde casi todo lo
  dice el juego se descarta. Necesita transcribir con la gráfica; si el juego habla en tu mismo
  idioma, no puede distinguirlo.
- Mejor aún: graba tu micrófono en una pista aparte y Nexora solo escuchará esa, aunque el juego
  hable español. En OBS: «Ajustes → Salida → Grabación», marca las pistas 1 y 2; y en «Propiedades
  avanzadas de audio», tu micrófono en las pistas 1 y 2 y todo lo demás solo en la 1. Los clips
  suenan con la pista 1. Nexora la encuentra sola; si se equivoca, elígela en «Crear clips».
- Whisper solo escucha donde alguien habla (detector Silero, menos de 1 MB, se descarga la primera
  vez): no inventa frases en los silencios y separa mejor cada una. Sin internet, transcribe igual
  que antes.
- La IA aprende de los momentos que quitas o recuperas antes de cortar, además de tus respuestas a
  «¿Te sirve?». «Olvidar», en Skills, lo borra.
- La IA puntúa cada momento de 0 a 100 (gancho, emoción y si se entiende solo; el volumen del
  audio también cuenta). «Cuántos clips de cada video» decide si se quedan los mejores, un
  número fijo o todos.
- «Mis clips» guarda dónde está cada clip de todos los trabajos (hasta 1000), con buscador por
  título, video o lo que se dice, para verlo, editarlo o publicarlo. La primera vez busca también
  los de antes. «Quitar» solo lo saca de la lista: el video no se borra.
- Antes de cortar, «Crear clips» enseña los momentos encontrados, también los descartados: se ven
  como quedarán, se quitan o recuperan, se mueve su inicio y su fin (hasta 60 s) y se corrige el
  título. Con «Dejarme elegir los momentos antes de cortar» apagado, corta sin preguntar. Los
  directos vigilados de Kick y la consola nunca preguntan.
- Los clips aparecen en «Crear clips», de mejor a peor nota, con su título, el video de origen y la
  duración, y botones para verlos, editarlos o abrir su carpeta (el montaje, si lo hay, sale primero).

```powershell
cargo run --release                       # aplicación de escritorio
cargo run --release -- --hardware         # equipo detectado, perfil y herramientas
cargo run --release -- --prepare          # descarga los modelos
cargo run --release -- --process a.mp4 b.mp4 --layout vertical --max-clip 60 --montage
```

Opciones de `--process`: `-o/--output`, `--layout original|horizontal|vertical|split`,
`--camera 1-4` o `X,Y,ANCHO,ALTO` (en % del video), `--quality auto|1080p|2k|4k`, `--max-clip`, `--clips mejores|todos|N`, `--montage`, `--subtitles`, `--skills`, `--niche`, `--language`, `--ollama-model`,
`--whisper-model`, `--software-encoder`, `--keep-temp`. Opción general: `--home CARPETA`.

Datos (ajustes, modelos, registros): `%LOCALAPPDATA%\NexoraIA`,
`~/Library/Application Support/NexoraIA` o `~/.local/share/nexora-ia`. Con un archivo
`.portable` junto al ejecutable se usa `./data`. Cada carpeta de salida incluye
`resumen_ia.json` (segmentos y momentos). Un trabajo nuevo nunca reemplaza archivos de otro:
si el nombre ya existe se añade `_2`, `_3`…

Las transcripciones y las respuestas de la IA se guardan en `transcripts/` y `answers/` de esa
carpeta: repetir un video con otro formato no lo vuelve a transcribir ni a analizar. Si
`settings.json` se daña, se recupera lo que se pueda leer y queda una copia en
`settings.roto.json`.

## Subtítulos y editor de video

Con «Poner subtítulos» (activado de serie en la app; `--subtitles` en consola) FFmpeg dibuja
lo que se dice en la misma pasada del corte, con la transcripción que ya existe. Necesita un
FFmpeg con libass; si no lo tiene, los clips salen sin subtítulos y el registro lo avisa.

**Editar video** abre un clip (botón «Editar» de la lista, o arrastrándolo) con vista previa y
sonido. Se puede recortar o alargar, cambiar el formato, corregir o agregar textos y sumar
música y un logo. «Guardar video» crea `…_editado.mp4` junto al clip, sin tocar el original.

- Cada clip guarda en `<datos>/edits` cómo se hizo, así que se edita desde el video original.
  Los clips anteriores a esta función se abren tal cual, sin sus textos.
- «Deshacer» y «Rehacer» (`Ctrl+Z` y `Ctrl+Y`) recorren los cambios del clip; en un texto, lo escrito.
- «Calidad» (también en «Crear clips») elige el tamaño del video final, hasta 4K. «Automática»
  usa el menor que conserva todo el detalle del original; uno mayor pesa más y no añade detalle.
  Instagram puede rechazar un vertical en 4K: para Reels, 1080p.
- La vista previa se genera al tamaño exacto que ocupa en la pantalla, sin ampliarla.
- gpui no trae reproductor: FFmpeg envía los fotogramas y el sonido (crate `rodio`). La vista
  previa y el archivo final usan los mismos filtros. En Linux, compilar necesita `libasound2-dev`.

## Skills

Una skill es una guía escrita que cualquier IA (local o en la nube) sigue al elegir y titular
los clips. En **Skills** se activan, se editan y se crean; viene incluida
`viral-niche-benchmarks`. El campo «Nicho o tema» de «Crear clips» les da contexto. Con una
skill activa, cada clip indica en la lista y en `resumen_ia.json` qué patrón se aplicó y qué
conviene revisar.

- Cada skill se abre en **Vista normal**, lista para leer. **Markdown** muestra el texto tal como
  se guarda, para editarlo; lo que cambies se ve en la vista normal antes de guardar.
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

Al buscar un canal se ve como en Kick: su portada, su foto y si está en directo, con sus directos
grabados por día. Al elegir uno, una tira muestra qué parte se va a descargar.

También se puede **seguir a streamers** (un clic en uno lista sus directos): cada 10 minutos Nexora mira si alguno terminó un
directo, lo descarga y saca los clips en segundo plano, de uno en uno y sin interrumpir el
trabajo del usuario. Tiene que estar abierta (puede estar minimizada); al abrirla recupera
hasta 3 directos por canal. Los clips quedan en `Directos de Kick/<directo>/`.

- Si la descarga se corta o cierras Nexora, sigue donde iba; un directo ya descargado no se
  baja otra vez. Si fallan los clips, lo intenta hasta 3 veces.
- Antes de descargar comprueba el espacio: por un momento hace falta el doble de lo que pesa.
- Mientras trabaja, el equipo no se suspende. Solo se abre una ventana por carpeta de datos.
- Habla directamente con Kick, sin páginas de descarga ni programas extra. Kick no documenta
  esas direcciones: si las cambia, hay que actualizar `src/video/kick.rs`.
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

La lógica va por capas, de la base a la ventana: `infra → system → ai → video → social → app`. Cada una usa
solo las anteriores, y `tests/architecture.rs` falla si alguna se salta el orden.

```
.
├── Cargo.toml            # workspace (miembro: ui) + paquete nexora-ia (bin NexoraIA)
├── rust-toolchain.toml   # versión fija de Rust
├── AGENTS.md             # reglas de estructura del proyecto
├── build.rs              # Windows: información de versión en el .exe
├── tests/process.rs      # el trabajo completo, con FFmpeg de verdad y la IA simulada
├── tests/architecture.rs # vigila que cada área use solo las de su base
├── ui/                   # crate nexora-ui: SOLO vistas gpui y estado de vista
│   └── src/
│       ├── lib.rs        # lo que usa la lógica: run(), Bindings, Ui, estado
│       ├── state.rs (+ state/)  # AppState y Action; en state/, el estado de cada página
│       ├── pages/        # una por pestaña
│       │   ├── studio.rs (+ studio/{videos,formats,review,work,results}.rs)  # Crear clips
│       │   ├── editor.rs (+ editor/{preview,texts}.rs), kick.rs (+ kick/{stretch,followed}.rs)
│       │   ├── history.rs, skills.rs, social.rs, setup.rs, assistant.rs
│       │   ├── providers.rs (+ providers/usage.rs)    # IA y su uso
│       │   └── onboarding.rs                          # guía de la primera vez
│       ├── shell/        # ventana, puente con la lógica, atajos, barra lateral, cabecera, paneles y avisos
│       └── parts/        # piezas compartidas: controles, textos, iconos, tema, cámara, deshacer…
└── src/
    ├── main.rs                 # ventana o modo consola, llamada a cada bind
    ├── app/                    # unión entre la ventana y la lógica
    │   ├── session.rs          # estado compartido UI ↔ hilos (Arc<Mutex>, guard())
    │   ├── settings.rs         # ajustes del usuario (settings.json)
    │   ├── installer.rs        # instala lo que falta
    │   ├── cli.rs              # argumentos: --hardware, --prepare, --process
    │   ├── notice.rs, fonts.rs, window.rs, updater.rs
    │   └── pages/              # el bind de cada página
    │       ├── studio.rs (+ studio/{review,samples}.rs)  # Crear clips
    │       ├── kick.rs (+ kick/{watch,profile}.rs)       # Kick, vigilancia y fotos de los canales
    │       ├── providers.rs (+ providers/usage.rs)      # IA elegida y gasto
    │       ├── assistant.rs (+ assistant/{tools,tests}.rs)  # agente Strands
    │       ├── library.rs      # catálogo de Ollama: versiones y descarga
    │       └── history.rs, editor.rs, skills.rs, social.rs, setup.rs, onboarding.rs
    ├── ai/                     # todo lo de IA
    │   ├── whisper.rs (+ whisper/{models,vulkan}.rs)  # transcripción, modelos y gráfica
    │   ├── llm.rs (+ llm/)     # Ollama: preguntas, respuestas guardadas, descargas y catálogo
    │   ├── moments.rs (+ moments/{rating,speech,taste}.rs)  # momentos: notas, frases y gustos
    │   ├── skills.rs (+ skills/github.rs)  # guías para la IA y descarga de GitHub
    │   └── providers.rs (+ providers/{catalog,models,usage}.rs)  # IAs, precios y gasto
    ├── video/                  # edición
    │   ├── media.rs (+ media/encoder.rs)  # FFmpeg/FFprobe, codificador por hardware
    │   ├── clip/               # un clip: editor (cortes y formatos), compose (filtros), player,
    │   │                       # recipe (cómo se hizo), history y quality
    │   ├── audio/              # loudness (volumen) y microphone (pista del micrófono)
    │   ├── subtitles.rs (+ subtitles/look.rs)  # subtítulos ASS y su estilo
    │   ├── kick.rs (+ kick/channel.rs)  # directos grabados y canales de Kick
    │   └── pipeline.rs (+ pipeline/)    # preflight, transcription, voices, analysis, editing, report
    ├── social/                 # redes: oauth, cuentas, youtube, tiktok, instagram, x
    ├── system/                 # el equipo
    │   ├── hardware.rs (+ hardware/windows.rs, linux.rs, macos.rs)
    │   └── profile.rs          # perfil adaptativo por gama
    └── infra/                  # utilidades de base: carpeta de datos, registro, archivos, descargas,
                                # procesos, espacio, avisos del sistema y tokens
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

### Ramas

`rama → developer → main`, siempre con pull request. A `main` solo llega `developer` (o `hotfix/…` en una
urgencia). Una vez por equipo, activa la comprobación que se hace antes de subir: impide subir directo a `main` o
`developer`, y pasa formato, clippy y pruebas si cambió el código.

```sh
git config core.hooksPath .githooks
```

Para que GitHub también lo exija: **Settings → Rules → Rulesets → New ruleset → Import a ruleset** y elige
`.github/rulesets/ramas.json`.

Dependabot (`.github/dependabot.yml`) busca versiones nuevas y abre pull requests hacia `developer`: cada lunes
las de Cargo (las pequeñas juntas; las mayores y gpui, aparte) y cada mes las de GitHub Actions y Rust. No une nada solo.

Cada cambio en `developer` o `main`, y cada pull request, pasa por
`.github/workflows/ci.yml`: formato, clippy y pruebas en los tres sistemas. Al subir a esas ramas deja
también los ejecutables para probar en **Actions → la ejecución → Artifacts** (14 días). `tests/process.rs`
ejecuta el trabajo completo; necesita FFmpeg y, si no está, se omite.

## Licencia

[MIT](LICENSE): cualquiera puede usar, copiar, cambiar y vender el código, siempre que conserve el aviso de autoría.
FFmpeg, whisper.cpp, Ollama y los modelos tienen cada uno su propia licencia.
