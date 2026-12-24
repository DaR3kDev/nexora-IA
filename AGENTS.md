# Guía del repositorio

Arquitectura tomada como referencia de LongshotLauncher, con la interfaz en gpui.

## Estructura

- El código de la aplicación va en `src/`; las vistas gpui, en `ui/` (crate `nexora-ui`).
  `ui/` no conoce la lógica: solo dibuja `AppState` y emite `Action`. `tests/` tiene la prueba del
  trabajo completo (`process.rs`) y la que vigila las capas (`architecture.rs`).
- Capas, de la base a la ventana: `infra → system → ai → video → social → app`. Cada área usa solo las
  anteriores; `main.rs` las une. Debajo de `app/` nada conoce los ajustes (`Settings`), la sesión ni la
  ventana (`Ui`, `Action`, `Toast`…): recibe lo que necesita como argumento y devuelve datos, o avisa con una
  función (`usage::on_change`). De `nexora_ui` solo usa tipos de datos (`TextLook`, `Spotted`…).
- `src/` solo tiene `main.rs` y carpetas por área. Cada carpeta tiene un `mod.rs` que solo declara
  sus módulos:
  - `app/`: sesión, ajustes (`settings`), consola (`cli`), instalador, avisos (`notice`), tipografías, ventana y
    actualizador; en `app/pages/`, un módulo por página: `studio` (Crear clips), `history` (Mis clips), `editor`,
    `skills`, `kick`, `social`, `providers` (IA, con `usage`), `assistant`, `setup`, `library` (catálogo de
    Ollama) y `onboarding`.
  - `ai/`: `whisper` (con sus modelos y Vulkan), `llm`, `moments` (con las notas y los gustos),
    `providers` (con precios y registro de uso) y `skills`.
  - `video/`: `media` (FFmpeg), `clip/` (corte, edición, búsqueda de la cámara, reproductor, receta e historial),
    `audio/` (volumen y micrófono), `subtitles`, `kick` y `pipeline` (el trabajo completo).
  - `social/` (publicar en redes), `system/` (hardware y perfil) e `infra/` (carpeta de datos, registro,
    archivos, procesos, tokens).
- Cada página tiene `bind(bindings, session, ui)`, que registra sus acciones; también
  `app/window` y `app/updater`. `main.rs`
  llama a cada `bind`.
- Cuando un módulo crece, se divide en `modulo.rs` (API y `bind`) más la carpeta `modulo/`
  con sus partes (`app/pages/assistant/`, `ai/providers/`, `video/pipeline/`,
  `system/hardware/`…). Las pruebas largas van en `modulo/tests.rs`.
- Código nuevo: va en la carpeta de su área, nunca suelto en `src/` ni en `ui/src/`.
- `ui/src/` solo tiene `lib.rs`, `state.rs` y tres carpetas:
  - `pages/`: un archivo por página, con el mismo nombre que en `src/app/pages/`. `studio/` tiene
    `videos.rs`, `formats.rs`, `review.rs` (elegir momentos antes de cortar), `work.rs` (progreso: pasos, onda y
    registro) y `results.rs`; `editor/`, `preview.rs` y `texts.rs`; `kick/`, `stretch.rs` y `followed.rs`;
    `providers/`, `usage.rs`.
  - `shell/`: lo que rodea a las páginas: `window.rs`, `bridge.rs` (`Ui` y `Bindings`), `keys.rs` (atajos), `sidebar.rs`, `page.rs` (cabecera: título,
    pestañas y acciones), `layout.rs` (paneles y medidas) y `toast.rs` (avisos).
  - `parts/`: piezas compartidas: `widgets.rs`, `input.rs`, `theme.rs`, `icons.rs`, `download.rs`
    (descargas), `picture.rs` (imágenes que llegan de la lógica), `camera.rs` (marcar la cámara),
    `text_look.rs` (estilo de los subtítulos), `markdown.rs` y `undo.rs` (deshacer).
  - `state.rs` tiene `AppState` y `Action`; el estado de cada página va en `state/<página>.rs`.
- Aspecto: cada página es una hoja con cabecera y paneles acoplados (`panes`), separados por una línea y sin
  tarjetas dentro de tarjetas: `pane`, `block` y `divided`. En una lista, lo elegido lleva la marca de corte
  naranja (`list_row`).
- Pantallas grandes: desde 1900×900 todo se dibuja mayor (`Screen::scale`), así que las medidas de controles y
  columnas van en `rems`, no en `px`. Lo que se lee o se rellena va en `column(ancho)`, centrado y sin estirarse.
- Trabajo pesado en `std::thread`; vuelve a la interfaz con `Ui::update`. La única parte
  async es el asistente (Strands), con un runtime tokio de un hilo creado bajo demanda.
- Mensajes: cómo terminó algo va en un aviso, `st.toast(Toast::done(..))` (`info`, `need`,
  `failed`), y los errores con `app/notice.rs`, que añade el botón que lo resuelve. En la
  página solo quedan el progreso y el siguiente paso (`status`).
- Toda descarga usa `Download` (`ui/src/parts/download.rs`): se le pasan los MB con `measure` y calcula
  porcentaje, velocidad y tiempo restante; se dibuja con `download_row`.
- Errores con `anyhow`; escritura de archivos con `fsx::atomic_write`; registro con
  `diagnostics::write`.

- `README.md` es la portada, corta y para quien usa la app; el detalle va en `docs/`, un archivo por tema.
- `packaging/`: los instaladores de cada sistema, que arma el CI. Instalan para el usuario, sin administrador, para que
  el actualizador pueda reemplazar el ejecutable. `firmar.sh` firma cada versión publicada y sube las firmas; la clave privada nunca se
  sube al repositorio ni a GitHub.

## Reglas

- Poca RAM: Whisper y la IA nunca cargados a la vez; nada de leer videos enteros en memoria.
- Nada se publica en una red sin que el usuario pulse el botón; el asistente no tiene esa herramienta.
- Tokens solo en el almacén seguro del sistema (`infra/secrets.rs`); nunca en ajustes ni registros.
- Ramas: `rama → developer → main`, siempre con pull request; nada se sube directo a `developer` ni a `main`.
- Lo que note quien usa la app se cuenta en `CHANGELOG.md`, en «Sin publicar», con palabras sencillas.
- La versión es la misma en `Cargo.toml` y `ui/Cargo.toml`. Dependabot propone las de las dependencias; una versión
  mayor se une solo tras probar la app.
- Antes de subir cambios: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`
  y `cargo test --workspace`.
- No subir modelos, videos, claves ni la carpeta `target/`.
