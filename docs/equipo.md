# Equipo y modelos

[← Volver al README](../README.md)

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
