# Guía del repositorio

Arquitectura tomada como referencia de LongshotLauncher, con la interfaz en gpui.

## Estructura

- El código de la aplicación va en `src/`; las vistas gpui, en `ui/` (crate `nexora-ui`).
  `ui/` no conoce la lógica: solo dibuja `AppState` y emite `Action`.
- `src/` solo tiene `main.rs` y carpetas por área: `app/` (sesión y un `bind` por
  pestaña, modo consola), `ai/` (Whisper, LLM, proveedores, asistente), `video/` (FFmpeg,
  cortes, pipeline), `social/` (publicar en redes), `system/` (hardware y perfil) e `infra/` (ajustes, registro,
  archivos, procesos, tokens). Cada carpeta tiene un `mod.rs` que solo declara sus módulos.
- Cada pestaña tiene un módulo con `bind(bindings, session, ui)` que registra sus acciones:
  `app/studio`, `app/history` (Mis clips), `app/editor`, `app/skills`, `app/kick`, `app/social`, `app/setup`, `app/library` (catálogo de Ollama), `ai/assistant`, `ai/usage` y `ai/providers`. `main.rs` llama a cada `bind`.
- Cuando un módulo crece, se divide en `modulo.rs` (API y `bind`) más la carpeta `modulo/`
  con sus partes (`ai/assistant/`, `ai/providers/`, `video/pipeline/`,
  `system/hardware/`…). Las pruebas largas van en `modulo/tests.rs`.
- Código nuevo: va en la carpeta de su área, nunca suelto en `src/`.
- En `ui/src/` hay un archivo por pestaña (`assistant.rs`, `studio.rs`, `history.rs`, `editor.rs`, `skills.rs`, `kick.rs`, `social.rs`, `providers.rs`,
  `setup.rs`) y los compartidos: `state.rs` (modelo), `toast.rs` (avisos), `download.rs` (descargas), `picture.rs` (imágenes que llegan de la lógica), `review.rs` (elegir momentos antes de cortar), `work.rs` (progreso del trabajo: pasos, onda del video y registro), `text_look.rs` (estilo de los subtítulos), `markdown.rs` (texto con formato), `page.rs` (cabecera de cada página: título, pestañas y acciones), `layout.rs` (paneles y medidas), `widgets.rs`, `input.rs`, `theme.rs`,
  `window.rs`.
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
- Toda descarga usa `Download` (`ui/src/download.rs`): se le pasan los MB con `measure` y calcula
  porcentaje, velocidad y tiempo restante; se dibuja con `download_row`.
- Errores con `anyhow`; escritura de archivos con `fsx::atomic_write`; registro con
  `diagnostics::write`.

## Reglas

- Poca RAM: Whisper y la IA nunca cargados a la vez; nada de leer videos enteros en memoria.
- Nada se publica en una red sin que el usuario pulse el botón; el asistente no tiene esa herramienta.
- Tokens solo en el almacén seguro del sistema (`infra/secrets.rs`); nunca en ajustes ni registros.
- Antes de subir cambios: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`
  y `cargo test --workspace`.
- No subir modelos, videos, claves ni la carpeta `target/`.
