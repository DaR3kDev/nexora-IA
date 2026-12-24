# Redes sociales

[← Volver al README](../README.md)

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
