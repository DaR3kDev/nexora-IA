# Desarrollo

[← Volver al README](../README.md)

## Compilar

Hace falta [Rust](https://rustup.rs); la versión sale de `rust-toolchain.toml`. En Linux, además, las bibliotecas que
instala `.github/actions/prepare/action.yml`.

```sh
cargo run --release
```

## Comprobar y subir cambios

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
├── build.rs              # Windows: icono e información de versión en el .exe
├── assets/               # icono
├── packaging/            # instaladores y firma de cada versión
├── docs/                 # esta documentación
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
