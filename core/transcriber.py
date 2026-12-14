from pathlib import Path
from typing import Any, Dict, List, Optional

from faster_whisper import WhisperModel
from hardware_perfil import PerfilHardware, detectar_perfil_hardware

DEFAULT_MODEL_SIZE = "small"
DEFAULT_LANGUAGE = "es"

_MODELO_CACHE: Optional[WhisperModel] = None
_PERFIL_CACHE: Optional[PerfilHardware] = None
_MODEL_SIZE_CACHE: Optional[str] = None


def obtener_modelo_whisper(
    model_size: str = DEFAULT_MODEL_SIZE,
    perfil: Optional[PerfilHardware] = None,
) -> tuple[WhisperModel, PerfilHardware]:
    """
    Carga y reutiliza WhisperModel según el perfil adaptativo detectado:
    - NVIDIA con CUDA: device='cuda', compute_type='float16' (o 'int8_float16')
    - AMD / CPU: device='cpu', compute_type='int8'
    """
    global _MODELO_CACHE, _PERFIL_CACHE, _MODEL_SIZE_CACHE

    perfil_objetivo = perfil or detectar_perfil_hardware()

    if (
        _MODELO_CACHE is not None
        and _PERFIL_CACHE == perfil_objetivo
        and _MODEL_SIZE_CACHE == model_size
    ):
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
                f"[transcriber] Aviso: falló CUDA ({exc}). Cayendo a CPU (int8)...",
                flush=True,
            )
            perfil_activo = PerfilHardware(
                modo="cpu",
                whisper_device="cpu",
                whisper_compute_type="int8",
                ollama_num_gpu=perfil_objetivo.ollama_num_gpu,
                gpu_vendor=perfil_objetivo.gpu_vendor,
                gpu_nombre=perfil_objetivo.gpu_nombre,
                vram_mb=perfil_objetivo.vram_mb,
            )
            modelo = WhisperModel(
                model_size,
                device=perfil_activo.whisper_device,
                compute_type=perfil_activo.whisper_compute_type,
            )
        else:
            raise

    _MODELO_CACHE = modelo
    _PERFIL_CACHE = perfil_activo
    _MODEL_SIZE_CACHE = model_size
    return modelo, perfil_activo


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
    archivo = Path(ruta_audio)
    if not archivo.exists():
        raise FileNotFoundError(f"No se encontró el archivo de audio: {archivo}")

    modelo, _ = obtener_modelo_whisper(model_size=model_size, perfil=perfil)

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