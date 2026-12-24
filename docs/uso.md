# Usar Nexora

[← Volver al README](../README.md)

## La ventana

La primera vez, una guía de tres pasos explica qué hace Nexora, instala lo que falta con un
botón y deja elegir entre IA local o en la nube (se puede saltar; `NEXORA_ONBOARDING=1` la
muestra otra vez). Después:

- Arrastra videos o una carpeta a cualquier parte de la ventana (o pulsa «Agregar videos»).
- «Forma del video» enseña tu primer video en cada formato, hecho con los mismos filtros que
  los clips, para elegir viéndolo.
- En «Dividido», «Encontrar la cámara» la busca sola en el video. Si no acierta y no está justo en una esquina, elige «Marcarla…» y arrastra sobre tu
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

## Consola y carpetas

Desde el código del proyecto; con la app instalada, `NexoraIA` y las mismas opciones.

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
