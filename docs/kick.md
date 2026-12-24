# Directos de Kick

[← Volver al README](../README.md)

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

## La cámara de cada streamer

Con el formato «Dividido», **Guardar cámara** recuerda para ese streamer la que tienes marcada en «Crear clips».
Sin una guardada, se usa la de «Crear clips».
