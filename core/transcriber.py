from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

from faster_whisper import WhisperModel
from hardware_perfil import PerfilHardware, detectar_perfil_hardware

DEFAULT_MODEL_SIZE = "small"
DEFAULT_LANGUAGE = "es"

_MODELO_CACHE: Optional[WhisperModel] = None
_CLAVE_CACHE: Optional[Tuple[str, str, str]] = None


def _construir_perfil_cpu_fallback(perfil_base: PerfilHardware) -> PerfilHardware:
    modelo_ollama = getattr(perfil_base, "ollama_modelo", "qwen2.5:3b")
    return PerfilHardware(
        modo="cpu",
        whisper_device="cpu",
        whisper_compute_type="int8",
        ollama_num_gpu=perfil_base.ollama_num_gpu,
        gpu_vendor=perfil_base.gpu_vendor,
        gpu_nombre=perfil_base.gpu_nombre,
        vram_mb=perfil_base.vram_mb,
        ollama_modelo=modelo_ollama,
    )


def obtener_modelo_whisper(
    model_size: str = DEFAULT_MODEL_SIZE,
    perfil: Optional[PerfilHardware] = None,
    forzar_cpu: bool = False,
) -> tuple[WhisperModel, PerfilHardware]:
    """
    Carga y reutiliza WhisperModel según el perfil adaptativo detectado:
    - NVIDIA con CUDA: device='cuda', compute_type='float16' (o 'int8_float16')
    - AMD / CPU: device='cpu', compute_type='int8'
    """
    global _MODELO_CACHE, _CLAVE_CACHE

    perfil_objetivo = perfil or detectar_perfil_hardware()
    if forzar_cpu and perfil_objetivo.whisper_device != "cpu":
        perfil_objetivo = _construir_perfil_cpu_fallback(perfil_objetivo)

    clave = (
        perfil_objetivo.whisper_device,
        perfil_objetivo.whisper_compute_type,
        model_size,
    )

    if _MODELO_CACHE is not None and _CLAVE_CACHE == clave:
        return _MODELO_CACHE, perfil_objetivo

    try:
        modelo = WhisperModel(
            model_size,
            device=perfil_objetivo.whisper_device,
            compute_type=perfil_objetivo.whisper_compute_type,
        )
        perfil_activo = perfil_objetivo
    except Exception as exc:
        if perfil_objetivo.whisper_device == "cuda":
            print(
                f"[transcriber] Aviso: falló CUDA al cargar Whisper ({exc}). Cayendo a CPU (int8)...",
                flush=True,
            )
            perfil_activo = _construir_perfil_cpu_fallback(perfil_objetivo)
            modelo = WhisperModel(
                model_size,
                device=perfil_activo.whisper_device,
                compute_type=perfil_activo.whisper_compute_type,
            )
        else:
            raise

    _MODELO_CACHE = modelo
    _CLAVE_CACHE = (
        perfil_activo.whisper_device,
        perfil_activo.whisper_compute_type,
        model_size,
    )
    return modelo, perfil_activo


def _ejecutar_transcripcion(
    modelo: WhisperModel,
    archivo: Path,
    idioma: Optional[str],
) -> List[Dict[str, Any]]:
    segmentos_iter, _ = modelo.transcribe(
        str(archivo),
        language=idioma,
        beam_size=5,
        vad_filter=True,
    )

    resultado: List[Dict[str, Any]] = []
    for seg in segmentos_iter:
        texto = (seg.text or "").strip()
        if not texto:
            continue
        resultado.append({
            "inicio": round(float(seg.start), 2),
            "fin": round(float(seg.end), 2),
            "texto": texto,
        })

    return resultado


def transcribir_audio(
    ruta_audio: str,
    model_size: str = DEFAULT_MODEL_SIZE,
    idioma: Optional[str] = DEFAULT_LANGUAGE,
    perfil: Optional[PerfilHardware] = None,
) -> List[Dict[str, Any]]:
    """
    Transcribe un archivo de audio (por ejemplo un bloque .wav) y devuelve una lista de
    diccionarios con 'inicio', 'fin' y 'texto'.
    """
    global _MODELO_CACHE, _CLAVE_CACHE

    archivo = Path(ruta_audio)
    if not archivo.exists():
        raise FileNotFoundError(f"No se encontró el archivo de audio: {archivo}")

    modelo, perfil_activo = obtener_modelo_whisper(model_size=model_size, perfil=perfil)

    try:
        return _ejecutar_transcripcion(modelo, archivo, idioma)
    except Exception as exc:
        if perfil_activo.whisper_device == "cuda":
            print(
                f"[transcriber] Aviso: falló transcripción en CUDA ({exc}). Reintentando en CPU (int8)...",
                flush=True,
            )
            _MODELO_CACHE = None
            _CLAVE_CACHE = None
            modelo_cpu, _ = obtener_modelo_whisper(
                model_size=model_size,
                perfil=perfil_activo,
                forzar_cpu=True,
            )
            return _ejecutar_transcripcion(modelo_cpu, archivo, idioma)
        raise
