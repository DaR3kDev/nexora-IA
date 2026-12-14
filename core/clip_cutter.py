from pathlib import Path
import re
import subprocess


def limpiar_nombre_archivo(texto: str) -> str:
    """Convierte un título en un nombre de archivo seguro para Windows."""
    limpio = re.sub(r'[\\/:*?"<>|]+', "", texto).strip()
    limpio = re.sub(r"\s+", "_", limpio)
    return limpio[:40] or "clip"


def cortar_clip(
    ruta_video: str,
    inicio_seg: float,
    fin_seg: float,
    ruta_salida: str,
    margen_antes: float = 0.5,
    margen_despues: float = 0.5,
) -> Path:
    """Corta un segmento de video entre inicio_seg y fin_seg usando FFmpeg."""
    video_path = Path(ruta_video)
    salida_path = Path(ruta_salida)

    if not video_path.exists():
        raise FileNotFoundError(f"No se encontró el video: {video_path}")

    inicio_real = max(0.0, float(inicio_seg) - margen_antes)
    fin_real = max(inicio_real + 0.5, float(fin_seg) + margen_despues)
    duracion = fin_real - inicio_real

    salida_path.parent.mkdir(parents=True, exist_ok=True)

    # -ss antes de -i hace una búsqueda rápida; re-codificamos para cortes precisos
    comando = [
        "ffmpeg",
        "-y",
        "-ss",
        f"{inicio_real:.2f}",
        "-i",
        str(video_path),
        "-t",
        f"{duracion:.2f}",
        "-c:v",
        "libx264",
        "-preset",
        "fast",
        "-crf",
        "23",
        "-c:a",
        "aac",
        str(salida_path),
    ]

    try:
        subprocess.run(
            comando,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            text=True,
            check=True,
        )
    except subprocess.CalledProcessError as error:
        raise RuntimeError(f"FFmpeg falló al cortar el clip:\n{error.stderr}") from error

    return salida_path


if __name__ == "__main__":
    base_dir = Path(__file__).resolve().parent.parent
    video_entrada = base_dir / "workspace" / "prueba.mp4"
    carpeta_clips = base_dir / "workspace" / "clips_prueba"

    # Momentos de ejemplo tomados de tu salida anterior
    ejemplos = [
        {"inicio": 30.7, "fin": 33.78, "titulo": "Presionar el boton"},
        {"inicio": 57.26, "fin": 60.42, "titulo": "Padea y huye"},
    ]

    for idx, item in enumerate(ejemplos, start=1):
        nombre = f"{idx:02d}_{limpiar_nombre_archivo(item['titulo'])}.mp4"
        destino = carpeta_clips / nombre
        print(f"Cortando [{item['inicio']}s - {item['fin']}s] -> {destino.name}")
        cortar_clip(str(video_entrada), item["inicio"], item["fin"], str(destino))

    print(f"\n¡Listo! Revisa la carpeta: {carpeta_clips}")