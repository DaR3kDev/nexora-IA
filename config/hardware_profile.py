import os
import shutil
import subprocess


def obtener_ram_gb() -> float:
    """Devuelve la RAM total del sistema en GB (aproximada)."""
    try:
        import psutil  # type: ignore
        return round(psutil.virtual_memory().total / (1024 ** 3), 2)
    except Exception:
        if hasattr(os, "sysconf") and "SC_PAGE_SIZE" in os.sysconf_names and "SC_PHYS_PAGES" in os.sysconf_names:
            pages = os.sysconf("SC_PHYS_PAGES")
            page_size = os.sysconf("SC_PAGE_SIZE")
            return round((pages * page_size) / (1024 ** 3), 2)
        return 16.0


def detectar_nvidia() -> tuple[bool, str | None, int | None]:
    """Revisa si hay una GPU NVIDIA disponible con nvidia-smi."""
    if not shutil.which("nvidia-smi"):
        return False, None, None

    try:
        resultado = subprocess.run(
            ["nvidia-smi", "--query-gpu=name,memory.total", "--format=csv,noheader,nounits"],
            capture_output=True,
            text=True,
            timeout=5,
            check=True,
        )
        primera_linea = resultado.stdout.strip().splitlines()[0]
        partes = [p.strip() for p in primera_linea.split(",")]
        nombre_gpu = partes[0] if len(partes) >= 1 else "NVIDIA GPU"
        vram_mb = int(float(partes[1])) if len(partes) >= 2 else None
        return True, nombre_gpu, vram_mb
    except Exception:
        return False, None, None


def construir_perfil() -> dict:
    """Elige el perfil de configuración según el hardware detectado."""
    ram_gb = obtener_ram_gb()
    tiene_nvidia, nombre_gpu, vram_mb = detectar_nvidia()

    if tiene_nvidia:
        vram_gb = (vram_mb / 1024) if vram_mb else 4.0
        return {
            "perfil": "nvidia_gpu",
            "resumen": f"{nombre_gpu} ({vram_gb:.1f} GB VRAM) | {ram_gb:.1f} GB RAM",
            "whisper_modelo": "large-v3-turbo" if vram_gb >= 4.0 else "medium",
            "whisper_dispositivo": "cuda",
            "whisper_tipo": "float16",
            "ollama_modelo": "qwen2.5:7b" if vram_gb >= 6.0 else "qwen2.5:3b",
            "ffmpeg_encoder": "h264_nvenc",
        }

    # Perfil pensado para equipos sin GPU NVIDIA (como Ryzen 5 3400G + 16 GB RAM)
    return {
        "perfil": "cpu_amd",
        "resumen": f"CPU / Integrados | {ram_gb:.1f} GB RAM",
        "whisper_modelo": "medium" if ram_gb >= 32 else "small",
        "whisper_dispositivo": "cpu",
        "whisper_tipo": "int8",
        "ollama_modelo": "qwen2.5:3b",
        "ffmpeg_encoder": "h264_amf",
    }


if __name__ == "__main__":
    perfil_actual = construir_perfil()
    print("=== PERFIL DETECTADO ===")
    for clave, valor in perfil_actual.items():
        print(f"{clave}: {valor}")