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
  `app/studio`, `app/editor`, `app/skills`, `app/kick`, `app/social`, `app/setup`, `ai/assistant` y `ai/providers`. `main.rs` llama a cada `bind`.
- Cuando un módulo crece, se divide en `modulo.rs` (API y `bind`) más la carpeta `modulo/`
  con sus partes (`ai/assistant/`, `ai/providers/`, `video/pipeline/`,
  `system/hardware/`…). Las pruebas largas van en `modulo/tests.rs`.
- Código nuevo: va en la carpeta de su área, nunca suelto en `src/`.
- En `ui/src/` hay un archivo por pestaña (`assistant.rs`, `studio.rs`, `editor.rs`, `skills.rs`, `kick.rs`, `social.rs`, `providers.rs`,
  `setup.rs`) y los compartidos: `state.rs` (modelo), `widgets.rs`, `input.rs`, `theme.rs`,
  `window.rs`.
- Trabajo pesado en `std::thread`; vuelve a la interfaz con `Ui::update`. La única parte
  async es el asistente (Strands), con un runtime tokio de un hilo creado bajo demanda.
- Errores con `anyhow`; escritura de archivos con `fsx::atomic_write`; registro con
  `diagnostics::write`.

## Reglas

- Poca RAM: Whisper y la IA nunca cargados a la vez; nada de leer videos enteros en memoria.
- Nada se publica en una red sin que el usuario pulse el botón; el asistente no tiene esa herramienta.
- Tokens solo en el almacén seguro del sistema (`infra/secrets.rs`); nunca en ajustes ni registros.
- Antes de subir cambios: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`
  y `cargo test --workspace`.
- No subir modelos, videos, claves ni la carpeta `target/`.
