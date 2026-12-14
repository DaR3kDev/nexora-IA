# CLIPPER IA LOCAL

Aplicación de escritorio que genera **clips cortos virales** (estilo TikTok, Reels y Shorts) a partir de videos largos, usando **IA 100% local**. No requiere internet ni servicios en la nube: la transcripción y el análisis del contenido corren en tu propia máquina.

El flujo es completamente automático:

1. Extrae el audio del video con **FFmpeg**.
2. Transcribe la voz con **faster-whisper** (Whisper local).
3. La IA (**Ollama** + `qwen2.5:3b`) analiza la transcripción y detecta los mejores 1-2 momentos por bloque.
4. Corta esos momentos como clips con **FFmpeg**.
5. (Opcional) Convierte los clips a formato **vertical 1080x1920** con división 50/50 (cámara arriba, juego abajo) para gameplay.

---

## Características

- **Interfaz gráfica** (CustomTkinter, tema oscuro) con vista previa del video, log de progreso en vivo y selección de carpeta de salida.
- **Detección adaptativa de hardware**: elige automáticamente el mejor perfil para tu GPU/CPU.
  - NVIDIA con CUDA: Whisper en GPU (`float16`).
  - AMD u otra GPU: Whisper en CPU, Ollama puede usar la GPU.
  - Sin GPU dedicada: todo en CPU (`int8`).
- **Procesamiento por bloques** de 10 minutos para no agotar la memoria en videos largos.
- **Clips de 20 a 90 segundos** (ideal 25-60 s), sin solapamientos.
- **Modo Split 50/50** con coordenadas ajustables en vivo para recortar la cámara del streamer y el gameplay.
- **Duración máxima de clip** configurable (15, 30, 60 o 90 segundos).
- **Modo CLI** (línea de comandos) para automatizar procesos.

---

## Requisitos

### Software externo (obligatorio)

| Herramienta | Para qué sirve | Instalación |
|---|---|---|
| **Python 3.10+** | Ejecutar el proyecto | [python.org/downloads](https://www.python.org/downloads/) |
| **FFmpeg** | Extraer audio y cortar clips | `winget install Gyan.FFmpeg` |
| **Ollama** | Servidor de IA local (análisis de momentos) | [https://ollama.com/download](https://ollama.com/download) |

### Modelo de IA

El proyecto usa el modelo **`qwen2.5:3b`** de Ollama. Debes descargarlo una sola vez:

```bash
ollama pull qwen2.5:3b
```

### Python

Requiere **Python 3.10 o superior**. Las dependencias están en `requirements.txt`:

```
customtkinter==6.0.0
faster-whisper==1.2.1
opencv-python-headless==5.1.0.95
pillow==11.3.0
requests==2.34.2
```

### Hardware recomendado

- **Mínimo**: CPU de 4 núcleos, 8 GB de RAM (funciona, pero lento).
- **Recomendado**: GPU NVIDIA con CUDA + 8 GB de VRAM para acelerar la transcripción.
- Con GPU NVIDIA se aprovecha CUDA en Whisper; sin ella, el proceso corre en CPU con `int8`.

---

## Instalación paso a paso (Windows)

### 1. Instalar Python

Descarga e instala Python 3.10 o superior desde [python.org/downloads](https://www.python.org/downloads/).
Marca la casilla **"Add Python to PATH"** durante la instalación.

Verifica que quedó instalado:

```powershell
python --version
```

### 2. Instalar FFmpeg

Abre PowerShell y ejecuta:

```powershell
winget install Gyan.FFmpeg
```

Cierra y vuelve a abrir la terminal para que el `PATH` se actualice. Verifica:

```powershell
ffmpeg -version
ffprobe -version
```

> El proyecto usa tanto `ffmpeg` como `ffprobe`. Ambos vienen incluidos en el paquete de Gyan.FFmpeg.

### 3. Instalar Ollama

1. Descarga Ollama desde [https://ollama.com/download](https://ollama.com/download).
2. Instálalo y asegúrate de que esté **en ejecución** (el servicio corre en `http://localhost:11434`).
3. Descarga el modelo:

```bash
ollama pull qwen2.5:3b
```

Verifica que Ollama responde:

```bash
ollama list
```

> Debe aparecer `qwen2.5:3b` en la lista. La aplicación **requiere que Ollama esté activo** mientras procesas un video.

### 4. Descargar el proyecto y crear el entorno virtual

Ubícate en la carpeta del proyecto y crea un entorno virtual:

```powershell
cd "ruta\a\ia local"
python -m venv .venv
```

Actívalo:

```powershell
.\.venv\Scripts\Activate.ps1
```

> Si PowerShell bloquea la activación, ejecuta primero:
> `Set-ExecutionPolicy -Scope Process -ExecutionPolicy Bypass`

### 5. Instalar las dependencias de Python

Con el entorno virtual activado:

```powershell
pip install --upgrade pip
pip install -r requirements.txt
```

> La primera vez que transcribas un video, `faster-whisper` descargará automáticamente el modelo Whisper (por defecto `small`). Esto requiere conexión a internet solo esa vez.

---

## Uso

### Interfaz gráfica (recomendado)

```powershell
python desktop_app.py
```

Pasos dentro de la app:

1. Pulsa **"Seleccionar video (.mp4)"** y elige tu archivo.
2. Elige el **Modo de exportación**:
   - `Sin Split (Normal)` / `Solo sacar clips`: genera los clips horizontales originales.
   - `Split 50/50`: genera clips verticales 1080x1920 con cámara arriba y juego abajo.
3. Si usas Split 50/50, ajusta las coordenadas con los deslizadores (verás las cajas **CAM** en cian y **GAME** en amarillo sobre la vista previa).
4. Elige la **Duración máxima del clip** (15 / 30 / 60 / 90 seg).
5. Pulsa **"Generar clips"** y observa el progreso en el panel de log.
6. Al terminar, pulsa **"Abrir carpeta de salida"** para ver los resultados.

### Línea de comandos (CLI)

```powershell
# Procesar un video (los clips se guardan en workspace/clips_<nombre>/)
python pipeline.py "C:\ruta\video.mp4"

# Especificar carpeta de salida
python pipeline.py "C:\ruta\video.mp4" -o "C:\salida\mis_clips"

# Conservar el .wav temporal (útil para depurar)
python pipeline.py "C:\ruta\video.mp4" --mantener-wav
```

Si no pasas ningún video, se procesa por defecto `workspace/prueba.mp4`.

---

## Estructura del proyecto

```
ia local/
├── desktop_app.py            # Interfaz gráfica (CustomTkinter)
├── pipeline.py              # Orquesta el flujo completo video -> clips
├── stylizer.py              # Formato vertical 50/50 (cámara + gameplay)
├── requirements.txt         # Dependencias de Python
├── ClipperIALocal.spec      # Configuración de PyInstaller (app sin consola)
├── ClipperIA.spec           # Configuración de PyInstaller (con consola)
├── config/
│   └── hardware_profile.py  # Perfil de hardware y modelos recomendados
├── core/
│   ├── audio_extractor.py   # Extrae audio WAV con FFmpeg
│   ├── transcriber.py       # Transcripción con faster-whisper
│   ├── moment_finder.py     # Detección de momentos con Ollama
│   ├── clip_cutter.py       # Corte de clips con FFmpeg
│   └── hardware_perfil.py   # Detección de GPU y ajuste de rendimiento
└── workspace/               # Carpeta de trabajo (se crea automáticamente)
```

### Detalle de los módulos

- **`pipeline.py`**: divide el video en bloques de 10 minutos, transcribe cada bloque, pide a la IA 1-2 momentos por bloque y luego corta los clips.
- **`core/transcriber.py`**: carga `faster-whisper` reutilizando el modelo en memoria y hace fallback a CPU si falla CUDA.
- **`core/moment_finder.py`**: consulta la API de Ollama en `http://localhost:11434/api/generate` pidiendo un JSON con los momentos destacados y los normaliza (20-90 s, sin solapamientos, con reintento en CPU si falla la GPU).
- **`core/clip_cutter.py`**: corta con FFmpeg re-codificando para cortes precisos (H.264 + AAC).
- **`core/hardware_perfil.py`**: detecta GPU NVIDIA/AMD/Intel y decide el dispositivo de Whisper y el `num_gpu` de Ollama.
- **`stylizer.py`**: aplica recortes (`crop`) y apila (`vstack`) cámara y juego en un video vertical 1080x1920.

---

## Resultados

Los clips se guardan por defecto en:

```
workspace/clips_<nombre_del_video>/
```

Cada clip se nombra `01_<titulo>.mp4`, `02_<titulo>.mp4`, etc., y junto a ellos se genera un archivo **`resumen_ia.json`** con:

- El video procesado.
- Todos los segmentos transcritos (inicio, fin, texto).
- Los momentos detectados por la IA (inicio, fin, título).

En modo Split 50/50, los clips estilizados se guardan en una carpeta adicional:

```
workspace/clips_<nombre_del_video>_split50/
```

---

## Compilar un ejecutable (.exe)

El proyecto incluye dos configuraciones de PyInstaller. Primero instala PyInstaller:

```powershell
pip install pyinstaller
```

Luego compila con una de las opciones:

```powershell
# Versión sin consola (app de escritorio normal)
pyinstaller ClipperIALocal.spec

# Versión con consola visible (útil para depurar)
pyinstaller ClipperIA.spec
```

El ejecutable quedará en la carpeta `dist/`.

> Nota: FFmpeg y Ollama **no** se incluyen en el ejecutable; deben estar instalados en el sistema y accesibles desde el `PATH`.

---

## Solución de problemas

| Problema | Causa probable | Solución |
|---|---|---|
| `ffmpeg no se reconoce como comando` | FFmpeg no está en el `PATH` | Reinstala con `winget install Gyan.FFmpeg` y reabre la terminal |
| `[moment_finder] Aviso al consultar Ollama` | Ollama no está corriendo | Abre Ollama y verifica con `ollama list` |
| `model 'qwen2.5:3b' not found` | Falta el modelo | Ejecuta `ollama pull qwen2.5:3b` |
| Uso de memoria muy alto / se congela | Video muy largo o poca RAM | Procesa videos más cortos o cierra otras apps |
| Transcripción muy lenta | Sin GPU / perfil CPU | Normal en CPU. Instala GPU NVIDIA + CUDA para acelerar |
| `falló CUDA ... Cayendo a CPU` | CUDA no disponible para CTranslate2 | Es automático; sigue funcionando aunque más lento |
| Los clips 50/50 recortan mal | Coordenadas del split | Ajusta los deslizadores CAM/GAME viendo la vista previa |

---

## Notas

- Todo el procesamiento es **local y privado**: no se envían datos a ningún servidor externo.
- El archivo `.wav` temporal se elimina al terminar (usa `--mantener-wav` en CLI para conservarlo).
- La primera ejecución descarga el modelo de Whisper; las siguientes veces es mucho más rápido.
