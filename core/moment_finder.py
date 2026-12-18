import json
import re
import urllib.error
import urllib.request
from typing import Any, Dict, List, Optional

try:
    from hardware_perfil import PerfilHardware, detectar_perfil_hardware
except ImportError:
    try:
        from core.hardware_perfil import PerfilHardware, detectar_perfil_hardware
    except ImportError:
        PerfilHardware = Any  # type: ignore[misc,assignment]
        detectar_perfil_hardware = None  # type: ignore[assignment]

OLLAMA_URL = "http://localhost:11434/api/generate"
DEFAULT_MODEL = "qwen2.5:3b"
DEFAULT_TIMEOUT: Optional[float] = 1200.0
MIN_CLIP_DURATION = 20.0
MAX_CLIP_DURATION = 90.0
DEFAULT_CLIP_DURATION = 45.0


def _obtener_inicio_seg(seg: Dict[str, Any]) -> Any:
    for clave in ("inicio", "start", "from"):
        if clave in seg:
            return seg[clave]
    return None


def _obtener_fin_seg(seg: Dict[str, Any]) -> Any:
    for clave in ("fin", "end", "to"):
        if clave in seg:
            return seg[clave]
    return None


def _obtener_texto_seg(seg: Dict[str, Any]) -> str:
    for clave in ("texto", "text", "content"):
        if clave in seg and seg[clave] is not None:
            return str(seg[clave]).strip()
    return ""


def _parsear_segundo(valor: Any) -> Optional[float]:
    """Convierte números o strings tipo '125.4', '125s', '02:05' a segundos float."""
    if valor is None or isinstance(valor, bool):
        return None
    if isinstance(valor, (int, float)):
        return float(valor)

    texto = str(valor).strip().lower().rstrip("s")
    if not texto:
        return None

    if ":" in texto:
        partes = texto.split(":")
        try:
            partes_num = [float(p) for p in partes]
        except ValueError:
            return None
        if len(partes_num) == 2:
            return partes_num[0] * 60.0 + partes_num[1]
        if len(partes_num) == 3:
            return partes_num[0] * 3600.0 + partes_num[1] * 60.0 + partes_num[2]
        return None

    try:
        return float(texto)
    except ValueError:
        return None


def _formatear_segmentos(segmentos: List[Dict[str, Any]], max_chars: int = 7000) -> str:
    """Convierte segmentos a texto legible con marcas de tiempo en segundos."""
    lineas: List[str] = []
    total_chars = 0

    for seg in segmentos:
        if not isinstance(seg, dict):
            continue
        ini = _parsear_segundo(_obtener_inicio_seg(seg))
        fin = _parsear_segundo(_obtener_fin_seg(seg))
        if ini is None:
            continue
        if fin is None:
            fin = ini

        texto = _obtener_texto_seg(seg)
        if not texto:
            continue

        linea = f"[{ini:.1f}s - {fin:.1f}s] {texto}"
        if total_chars + len(linea) + 1 > max_chars:
            break

        lineas.append(linea)
        total_chars += len(linea) + 1

    return "\n".join(lineas)


def _extraer_json_array(raw_text: str) -> List[Dict[str, Any]]:
    """Extrae una lista de objetos JSON incluso si el modelo añade texto extra o Markdown."""
    if not raw_text:
        return []

    limpio = re.sub(r"```(?:json)?", "", raw_text, flags=re.IGNORECASE).replace("```", "").strip()

    try:
        data = json.loads(limpio)
        if isinstance(data, list):
            return [item for item in data if isinstance(item, dict)]
        if isinstance(data, dict):
            for clave in ("momentos", "clips", "segments", "results", "data"):
                if isinstance(data.get(clave), list):
                    return [item for item in data[clave] if isinstance(item, dict)]
            return [data]
    except json.JSONDecodeError:
        pass

    match_lista = re.search(r"\[[\s\S]*\]", limpio)
    if match_lista:
        try:
            data = json.loads(match_lista.group(0))
            if isinstance(data, list):
                return [item for item in data if isinstance(item, dict)]
        except json.JSONDecodeError:
            pass

    objetos: List[Dict[str, Any]] = []
    for match_obj in re.finditer(r"\{[^{}]*\}", limpio):
        try:
            obj = json.loads(match_obj.group(0))
            if isinstance(obj, dict):
                objetos.append(obj)
        except json.JSONDecodeError:
            continue

    return objetos


def _normalizar_momentos(
    candidatos: List[Dict[str, Any]],
    rango_min: float,
    rango_max: float,
    min_clips: int = 1,
    max_clips: int = 2,
    segmentos_fallback: Optional[List[Dict[str, Any]]] = None,
) -> List[Dict[str, Any]]:
    """
    Normaliza cada momento con claves 'inicio', 'fin' y 'titulo':
    - Queda dentro de [rango_min, rango_max] con inicio < fin.
    - Ajusta la duración para que esté entre MIN_CLIP_DURATION (20s) y MAX_CLIP_DURATION (90s).
    - Evita duplicados/solapamientos altos y respeta 'max_clips'.
    """
    if rango_max <= rango_min:
        return []

    duracion_rango = rango_max - rango_min
    normalizados: List[Dict[str, Any]] = []

    for item in candidatos:
        ini_raw = item.get("inicio", item.get("start", item.get("from")))
        fin_raw = item.get("fin", item.get("end", item.get("to")))

        inicio = _parsear_segundo(ini_raw)
        fin = _parsear_segundo(fin_raw)

        if inicio is None and fin is None:
            continue
        if inicio is None and fin is not None:
            inicio = fin - DEFAULT_CLIP_DURATION
        if fin is None and inicio is not None:
            fin = inicio + DEFAULT_CLIP_DURATION

        inicio = max(rango_min, min(inicio, rango_max - min(MIN_CLIP_DURATION, duracion_rango)))
        fin = max(inicio + 1.0, min(fin, rango_max))

        if duracion_rango < MIN_CLIP_DURATION:
            inicio = rango_min
            fin = rango_max
        else:
            duracion = fin - inicio
            if duracion < MIN_CLIP_DURATION:
                fin = inicio + MIN_CLIP_DURATION
                if fin > rango_max:
                    fin = rango_max
                    inicio = max(rango_min, fin - MIN_CLIP_DURATION)

            if (fin - inicio) > MAX_CLIP_DURATION:
                fin = min(rango_max, inicio + MAX_CLIP_DURATION)

        es_duplicado = False
        for existente in normalizados:
            inter_ini = max(inicio, existente["inicio"])
            inter_fin = min(fin, existente["fin"])
            if inter_fin > inter_ini:
                solape = inter_fin - inter_ini
                menor_dur = min(fin - inicio, existente["fin"] - existente["inicio"])
                if menor_dur > 0 and (solape / menor_dur) >= 0.7:
                    es_duplicado = True
                    break

        if es_duplicado:
            continue

        titulo = str(
            item.get("titulo") or item.get("title") or item.get("motivo") or "Clip destacado"
        ).strip()
        normalizados.append({
            "inicio": round(inicio, 2),
            "fin": round(fin, 2),
            "titulo": titulo[:80] if titulo else "Clip destacado",
        })

        if len(normalizados) >= max_clips:
            break

    if len(normalizados) < min_clips and segmentos_fallback:
        dur_objetivo = min(duracion_rango, max(MIN_CLIP_DURATION, min(45.0, MAX_CLIP_DURATION)))
        if dur_objetivo >= 5.0:
            ini_fb = rango_min
            fin_fb = min(rango_max, ini_fb + dur_objetivo)
            normalizados.append({
                "inicio": round(ini_fb, 2),
                "fin": round(fin_fb, 2),
                "titulo": "Momento destacado del bloque",
            })

    return normalizados[:max_clips]


def _resolver_modelo(
    perfil: Optional[Any] = None,
    model: Optional[str] = None,
) -> str:
    """Obtiene el modelo desde el parámetro explícito, el perfil de hardware o DEFAULT_MODEL."""
    if model and model.strip():
        return model.strip()

    perfil_uso = perfil
    if perfil_uso is None and callable(detectar_perfil_hardware):
        try:
            perfil_uso = detectar_perfil_hardware()
        except Exception:
            perfil_uso = None

    if perfil_uso is not None:
        modelo_perfil = getattr(perfil_uso, "ollama_modelo", None)
        if isinstance(modelo_perfil, str) and modelo_perfil.strip():
            return modelo_perfil.strip()

    return DEFAULT_MODEL


def _resolver_num_gpu(
    perfil: Optional[Any] = None,
    num_gpu: Optional[int] = None,
) -> int:
    """Obtiene num_gpu desde el parámetro explícito o desde el perfil de hardware."""
    if num_gpu is not None:
        return int(num_gpu)

    perfil_uso = perfil
    if perfil_uso is None and callable(detectar_perfil_hardware):
        try:
            perfil_uso = detectar_perfil_hardware()
        except Exception:
            perfil_uso = None

    if perfil_uso is not None:
        return int(getattr(perfil_uso, "ollama_num_gpu", -1))

    return -1


def _consultar_ollama(
    prompt: str,
    model: str = DEFAULT_MODEL,
    timeout: Optional[float] = DEFAULT_TIMEOUT,
    num_gpu: Optional[int] = None,
) -> str:
    """Envía el prompt a la API local de Ollama aplicando num_gpu y format json."""
    options: Dict[str, Any] = {
        "temperature": 0.3,
    }
    if num_gpu is not None:
        options["num_gpu"] = int(num_gpu)

    payload = {
        "model": model,
        "prompt": prompt,
        "format": "json",
        "stream": False,
        "options": options,
    }
    req = urllib.request.Request(
        OLLAMA_URL,
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            cuerpo = json.loads(resp.read().decode("utf-8"))
            return str(cuerpo.get("response", ""))
    except (urllib.error.URLError, TimeoutError, json.JSONDecodeError) as exc:
        print(f"[moment_finder] Aviso al consultar Ollama ({model}, num_gpu={num_gpu}): {exc}")
        return ""


def _ejecutar_con_reintento_cpu(
    prompt: str,
    model: str,
    timeout: Optional[float],
    num_gpu_efectivo: int,
) -> tuple[str, List[Dict[str, Any]]]:
    """Consulta un modelo y reintenta en CPU si la primera respuesta viene vacía."""
    respuesta = _consultar_ollama(
        prompt,
        model=model,
        timeout=timeout,
        num_gpu=num_gpu_efectivo,
    )

    if not respuesta.strip() and num_gpu_efectivo != 0:
        print(
            f"[moment_finder] Reintentando {model} en CPU (num_gpu=0) tras respuesta vacía/fallo con GPU...",
            flush=True,
        )
        respuesta = _consultar_ollama(
            prompt,
            model=model,
            timeout=timeout,
            num_gpu=0,
        )

    candidatos = _extraer_json_array(respuesta)
    return respuesta, candidatos


def buscar_momentos_con_ollama(
    segmentos: List[Dict[str, Any]],
    min_clips: int = 1,
    max_clips: int = 2,
    timeout: Optional[float] = DEFAULT_TIMEOUT,
    model: Optional[str] = None,
    perfil: Optional[Any] = None,
    num_gpu: Optional[int] = None,
) -> List[Dict[str, Any]]:
    """
    Analiza un bloque o tramo de segmentos (con marcas de tiempo absolutas)
    y devuelve entre 'min_clips' y 'max_clips' momentos de 20 a 90 segundos
    con claves 'inicio', 'fin' y 'titulo'.
    """
    if not segmentos:
        return []

    min_clips = max(1, min_clips)
    max_clips = max(min_clips, max_clips)

    inicios = [_parsear_segundo(_obtener_inicio_seg(s)) for s in segmentos if isinstance(s, dict)]
    fines = [_parsear_segundo(_obtener_fin_seg(s)) for s in segmentos if isinstance(s, dict)]
    inicios_validos = [x for x in inicios if x is not None]
    fines_validos = [x for x in fines if x is not None]

    if not inicios_validos or not fines_validos:
        return []

    rango_min = min(inicios_validos)
    rango_max = max(fines_validos)
    if rango_max <= rango_min:
        return []

    transcripcion = _formatear_segmentos(segmentos)
    if not transcripcion.strip():
        return []

    objetivo_clips = max_clips if (rango_max - rango_min) >= 120.0 else min_clips

    prompt = f"""Eres un editor experto en clips cortos virales para TikTok, Reels y Shorts.
Analiza ÚNICAMENTE este tramo de transcripción que va desde {rango_min:.1f}s hasta {rango_max:.1f}s.

Selecciona {objetivo_clips} momento(s) distintos, divertidos, tensos o llamativos dentro de este tramo.
Reglas obligatorias:
1. Cada clip debe durar entre 20 y 90 segundos (idealmente entre 25 y 60 segundos) y no solaparse con otro clip elegido.
2. "inicio" y "fin" deben estar en segundos absolutos dentro de [{rango_min:.1f}, {rango_max:.1f}] y cumplir inicio < fin.
3. "titulo" debe resumir con 3 a 8 palabras qué ocurre o se dice en ese tramo (nunca copies el ejemplo).
4. Responde ÚNICAMENTE con un JSON válido con la clave "momentos".

Ejemplo de estructura:
{{
  "momentos": [
    {{"inicio": 120.0, "fin": 165.0, "titulo": "Persecución policial y caos al volante"}}
  ]
}}

Transcripción:
{transcripcion}
"""

    modelo_efectivo = _resolver_modelo(perfil=perfil, model=model)
    num_gpu_efectivo = _resolver_num_gpu(perfil=perfil, num_gpu=num_gpu)

    respuesta, candidatos = _ejecutar_con_reintento_cpu(
        prompt=prompt,
        model=modelo_efectivo,
        timeout=timeout,
        num_gpu_efectivo=num_gpu_efectivo,
    )

    if not candidatos and modelo_efectivo != DEFAULT_MODEL:
        print(
            f"[moment_finder] Fallback automático de '{modelo_efectivo}' a '{DEFAULT_MODEL}'...",
            flush=True,
        )
        respuesta_fb, candidatos_fb = _ejecutar_con_reintento_cpu(
            prompt=prompt,
            model=DEFAULT_MODEL,
            timeout=timeout,
            num_gpu_efectivo=num_gpu_efectivo,
        )
        if candidatos_fb:
            respuesta = respuesta_fb
            candidatos = candidatos_fb

    if not candidatos:
        print(f"[DEBUG OLLAMA SIN CANDIDATOS]: {repr(respuesta[:300])}", flush=True)

    return _normalizar_momentos(
        candidatos=candidatos,
        rango_min=rango_min,
        rango_max=rango_max,
        min_clips=min_clips,
        max_clips=max_clips,
        segmentos_fallback=segmentos,
    )


def buscar_momentos_en_bloque(
    segmentos_bloque: List[Dict[str, Any]],
    min_clips: int = 1,
    max_clips: int = 2,
    timeout: Optional[float] = DEFAULT_TIMEOUT,
    model: Optional[str] = None,
    perfil: Optional[Any] = None,
    num_gpu: Optional[int] = None,
) -> List[Dict[str, Any]]:
    """Alias semántico para análisis por bloque (1 a 2 clips por bloque)."""
    return buscar_momentos_con_ollama(
        segmentos=segmentos_bloque,
        min_clips=min_clips,
        max_clips=max_clips,
        timeout=timeout,
        model=model,
        perfil=perfil,
        num_gpu=num_gpu,
    )
