from pathlib import Path
import subprocess

PRESETS_CAMARA = {
    "Arriba Izquierda": {"cam_x": 0.0, "cam_y": 0.0, "cam_w": 0.28, "cam_h": 0.35},
    "Arriba Derecha":   {"cam_x": 0.72, "cam_y": 0.0, "cam_w": 0.28, "cam_h": 0.35},
    "Abajo Izquierda":  {"cam_x": 0.0, "cam_y": 0.65, "cam_w": 0.28, "cam_h": 0.35},
    "Abajo Derecha":    {"cam_x": 0.72, "cam_y": 0.65, "cam_w": 0.28, "cam_h": 0.35},
}


def estilizar_split_vertical(
    ruta_clip_entrada: str,
    ruta_clip_salida: str,
    cam_x: float = 0.0,
    cam_y: float = 0.0,
    cam_w: float = 0.28,
    cam_h: float = 0.35,
    game_x: float = 0.15,
    game_y: float = 0.0,
    game_w: float = 0.70,
    game_h: float = 1.0,
) -> Path:
    """Convierte un clip horizontal a vertical 1080x1920 dividido 50/50 (cámara arriba, juego abajo)."""
    entrada = Path(ruta_clip_entrada)
    salida = Path(ruta_clip_salida)

    if not entrada.exists():
        raise FileNotFoundError(f"No se encontró el clip: {entrada}")

    salida.parent.mkdir(parents=True, exist_ok=True)

    filtro_cam = (
        f"[0:v]crop=iw*{cam_w:.3f}:ih*{cam_h:.3f}:iw*{cam_x:.3f}:ih*{cam_y:.3f},"
        f"scale=1080:960:force_original_aspect_ratio=increase,crop=1080:960,setsar=1[top]"
    )
    filtro_game = (
        f"[0:v]crop=iw*{game_w:.3f}:ih*{game_h:.3f}:iw*{game_x:.3f}:ih*{game_y:.3f},"
        f"scale=1080:960:force_original_aspect_ratio=increase,crop=1080:960,setsar=1[bottom]"
    )
    filtro_completo = f"{filtro_cam};{filtro_game};[top][bottom]vstack=inputs=2[vout]"

    comando = [
        "ffmpeg",
        "-y",
        "-i",
        str(entrada),
        "-filter_complex",
        filtro_completo,
        "-map",
        "[vout]",
        "-map",
        "0:a?",
        "-c:v",
        "libx264",
        "-preset",
        "fast",
        "-crf",
        "22",
        "-c:a",
        "aac",
        "-b:a",
        "128k",
        str(salida),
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
        raise RuntimeError(f"FFmpeg falló al estilizar el clip:\n{error.stderr}") from error

    return salida