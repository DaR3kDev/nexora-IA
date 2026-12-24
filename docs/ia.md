# La IA y el asistente

[← Volver al README](../README.md)

## Elegir la IA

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

## El asistente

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
