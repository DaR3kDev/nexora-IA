---
name: viral-niche-benchmarks
description: "Investiga y toma como referencia los clips virales, formatos dominantes y patrones de retención de un nicho concreto (como un juego específico o una comunidad de Just Chatting) antes de seleccionar o titular clips. Úsala cuando el usuario pida benchmarks del nicho, revisar qué clips funcionan más en un juego, comparar referencias virales o alinear su pipeline de clips con tendencias reales."
---

# viral-niche-benchmarks

Investiga el benchmark de un nicho (juego, categoría o comunidad de charla) y extrae patrones de referencia accionables para detectar y titular clips con mayor potencial viral.

## Cuándo usarla

- El usuario quiere que el análisis de clips se base en los clips más virales o formatos dominantes de un juego concreto.
- El usuario pide estudiar referencias de nicho antes de cortar o publicar en TikTok, Shorts o Reels.
- El usuario necesita traducir tendencias observadas en el nicho a reglas de gancho, duración, ritmo y títulos para su transcripción o `resumen_ia.json`.

## Pasos

1. **Delimitar el nicho y el formato:**
   - Identifica juego o subnicho (por ejemplo, sandbox con mods, shooter táctico, horror cooperativo, charla o debate).
   - Define plataforma destino y duración dominante del nicho.
2. **Reunir referencias virales verificables:**
   - Usa búsqueda web cuando haya herramientas disponibles para localizar clips, compilaciones o patrones recientes de alto rendimiento en ese nicho.
   - Si no hay acceso a internet o a fuentes en vivo, declara explícitamente la limitación y trabaja con arquetipos del nicho marcados como `referencia no verificada en vivo`, sin inventar URLs, vistas ni métricas exactas.
3. **Extraer patrones de referencia (no copiar literal):**
   - **Arquetipos dominantes:** qué tipo de momento se repite más en el top del nicho (bugs de física, traiciones, clutches, hot takes, respuestas al chat).
   - **Estructura de gancho:** qué ocurre en los primeros 1 a 3 segundos (visual, audio, texto en pantalla).
   - **Ritmo y cierre:** cortes rápidos, silencios eliminados, remate o pregunta final.
   - **Códigos de título:** fórmulas cortas y tono de la comunidad.
4. **Mapear el benchmark al material del usuario:**
   - Cruza los patrones detectados con los segmentos o `resumen_ia.json` del directo.
   - Entrega una ficha por clip candidato con: `inicio`, `fin`, `referencia_nicho`, `patron_aplicado`, `titulo_propuesto` y `riesgo_o_ajuste` (por ejemplo, errores de transcripción o falta de contexto).

## Errores comunes (Gotchas)

- No inventes estadísticas, vistas, títulos exactos ni enlaces de videos que no hayas verificado en resultados de búsqueda.
- No confundas la meta de un juego competitivo con la de un juego de humor o mods; adapta el criterio al subnicho.
- No copies chistes internos ajenos si el clip del creador no tiene el mismo setup visual o narrativo.
