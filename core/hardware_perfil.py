from dataclasses import dataclass
import json
import shutil
import subprocess
from typing import Optional


@dataclass(frozen=True)
class PerfilHardware:
    modo: str  # "nvidia_cuda", "amd_gpu" o "cpu"
    whisper_device: str  # "cuda" o "cpu"
    whisper_compute_type: str  # "float16", "int8_float16" o "int8"
    ollama_num_gpu: int  # -1 = automático/GPU si Ollama la soporta, 0 = forzar CPU
    gpu_vendor: str = "cpu"  # "nvidia", "amd", "intel" o "cpu"
    gpu_nombre: Optional[str] = None
    vram_mb: Optional[int] = None
    ollama_modelo: str = "qwen2.5:3b"


def _elegir_modelo_ollama(modo: str, vram_mb: Optional[int]) -> str:
    """Selecciona modelo de Ollama según modo y VRAM detectada."""
    if modo == "nvidia_cuda" and vram_mb is not None and vram_mb >= 7500:
        return "qwen2.5:7b"
    if modo in ("nvidia_cuda", "amd_gpu") and vram_mb is not None and vram_mb >= 4000:
        return "qwen3.5:4b"
    return "qwen2.5:3b"


def _consultar_nvidia_smi() -> tuple[bool, Optional[str], Optional[int]]:
    """Detecta GPU NVIDIA y su VRAM si nvidia-smi está disponible."""
    if shutil.which("nvidia-smi") is None:
        return False, None, None

    try:
        proc = subprocess.run(
            [
                "nvidia-smi",
                "--query-gpu=name,memory.total",
                "--format=csv,noheader,nounits",
            ],
            capture_output=True,
            text=True,
            timeout=5,
            check=True,
        )
        primera_linea = proc.stdout.strip().splitlines()[0] if proc.stdout.strip() else ""
        if not primera_linea or "," not in primera_linea:
            return False, None, None

        nombre, vram_str = [part.strip() for part in primera_linea.split(",", 1)]
        vram_mb: Optional[int] = None
        try:
            vram_mb = int(float(vram_str))
        except ValueError:
            vram_mb = None

        return True, nombre or "NVIDIA GPU", vram_mb
    except (subprocess.SubprocessError, OSError, IndexError):
        return False, None, None


def _detectar_gpu_windows() -> tuple[str, Optional[str], Optional[int]]:
    """Detecta GPUs NVIDIA, AMD o Intel en Windows usando PowerShell/WMI."""
    if shutil.which("powershell") is None:
        return "cpu", None, None

    cmd = (
        "Get-CimInstance Win32_VideoController | "
        "Select-Object Name, AdapterRAM | ConvertTo-Json -Compress"
    )
    try:
        proc = subprocess.run(
            ["powershell", "-NoProfile", "-Command", cmd],
            capture_output=True,
            text=True,
            timeout=6,
            check=True,
        )
        raw = proc.stdout.strip()
        if not raw:
            return "cpu", None, None

        data = json.loads(raw)
        items = data if isinstance(data, list) else [data]

        candidatos_amd_nvidia: list[tuple[str, str, Optional[int]]] = []
        candidatos_otros: list[tuple[str, str, Optional[int]]] = []

        for item in items:
            if not isinstance(item, dict):
                continue
            nombre = str(item.get("Name") or "").strip()
            if not nombre:
                continue

            nombre_low = nombre.lower()
            vram_bytes = item.get("AdapterRAM")
            vram_mb: Optional[int] = None
            if isinstance(vram_bytes, (int, float)) and vram_bytes > 0:
                vram_mb = int(vram_bytes // (1024 * 1024))

            if (
                "nvidia" in nombre_low
                or "geforce" in nombre_low
                or "rtx" in nombre_low
                or "gtx" in nombre_low
            ):
                candidatos_amd_nvidia.append(("nvidia", nombre, vram_mb))
            elif "amd" in nombre_low or "radeon" in nombre_low:
                candidatos_amd_nvidia.append(("amd", nombre, vram_mb))
            elif "intel" in nombre_low:
                candidatos_otros.append(("intel", nombre, vram_mb))
            else:
                candidatos_otros.append(("gpu", nombre, vram_mb))

        if candidatos_amd_nvidia:
            return candidatos_amd_nvidia[0]
        if candidatos_otros:
            return candidatos_otros[0]
        return "cpu", None, None
    except (subprocess.SubprocessError, OSError, json.JSONDecodeError, TypeError):
        return "cpu", None, None


def _soporta_ctranslate2_cuda() -> tuple[bool, str]:
    """Verifica si CTranslate2 soporta CUDA para faster-whisper."""
    try:
        import ctranslate2

        tipos_cuda = ctranslate2.get_supported_compute_types("cuda")
        if not tipos_cuda:
            return False, "int8"
        if "float16" in tipos_cuda:
            return True, "float16"
        if "int8_float16" in tipos_cuda:
            return True, "int8_float16"
        return True, next(iter(tipos_cuda))
    except Exception:
        return False, "int8"


def detectar_perfil_hardware() -> PerfilHardware:
    """
    Selecciona perfil adaptativo para NVIDIA, AMD o CPU:
    - NVIDIA con CUDA: Whisper en CUDA (float16/int8_float16) + Ollama con GPU habilitada.
    - AMD (u otra GPU sin CUDA): Whisper en CPU (int8) + Ollama con GPU habilitada si el motor lo soporta.
    - Sin GPU dedicada: Whisper en CPU (int8) + Ollama en CPU (num_gpu=0).
    """
    smi_ok, gpu_nv_nombre, vram_nv = _consultar_nvidia_smi()
    if smi_ok:
        ct2_ok, compute_gpu = _soporta_ctranslate2_cuda()
        if ct2_ok:
            return PerfilHardware(
                modo="nvidia_cuda",
                whisper_device="cuda",
                whisper_compute_type=compute_gpu,
                ollama_num_gpu=-1,
                gpu_vendor="nvidia",
                gpu_nombre=gpu_nv_nombre,
                vram_mb=vram_nv,
                ollama_modelo=_elegir_modelo_ollama("nvidia_cuda", vram_nv),
            )

    vendor, gpu_nombre, vram_mb = _detectar_gpu_windows()
    vram_final = vram_nv if vram_nv is not None else vram_mb
    nombre_final = gpu_nv_nombre or gpu_nombre

    if vendor == "nvidia":
        ct2_ok, compute_gpu = _soporta_ctranslate2_cuda()
        if ct2_ok:
            return PerfilHardware(
                modo="nvidia_cuda",
                whisper_device="cuda",
                whisper_compute_type=compute_gpu,
                ollama_num_gpu=-1,
                gpu_vendor="nvidia",
                gpu_nombre=nombre_final,
                vram_mb=vram_final,
                ollama_modelo=_elegir_modelo_ollama("nvidia_cuda", vram_final),
            )

    if vendor == "amd":
        return PerfilHardware(
            modo="amd_gpu",
            whisper_device="cpu",
            whisper_compute_type="int8",
            ollama_num_gpu=-1,
            gpu_vendor="amd",
            gpu_nombre=nombre_final,
            vram_mb=vram_final,
            ollama_modelo=_elegir_modelo_ollama("amd_gpu", vram_final),
        )

    return PerfilHardware(
        modo="cpu",
        whisper_device="cpu",
        whisper_compute_type="int8",
        ollama_num_gpu=0,
        gpu_vendor=vendor,
        gpu_nombre=nombre_final,
        vram_mb=vram_final,
        ollama_modelo=_elegir_modelo_ollama("cpu", vram_final),
    )
