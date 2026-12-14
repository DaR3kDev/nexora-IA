from pathlib import Path
import subprocess


def extraer_audio_wav(ruta_video: str, ruta_audio_salida: str) -> Path:
    """Extrae el audio de un video en formato WAV mono a 16 kHz usando FFmpeg."""
    video_path = Path(ruta_video)
    salida_path = Path(ruta_audio_salida)

    # Verifica que el video exista antes de llamar a FFmpeg
    if not video_path.exists():
        raise FileNotFoundError(f"No se encontró el video: {video_path}")

    # Asegura que exista la carpeta donde se guardará el audio
    salida_path.parent.mkdir(parents=True, exist_ok=True)

    comando = [
        "ffmpeg",
        "-y",
        "-i",
        str(video_path),
        "-vn",
        "-ac",
        "1",
        "-ar",
        "16000",
        str(salida_path),
    ]

    try:
        subprocess.run(
            comando,
            stdout=subprocess.DEVNULL,  # Oculta mensajes técnicos largos si todo va bien
            stderr=subprocess.PIPE,     # Guarda el error por si algo falla
            text=True,
            check=True,
        )
    except subprocess.CalledProcessError as error:
        raise RuntimeError(f"FFmpeg falló al extraer el audio:\n{error.stderr}") from error

    return salida_path


if __name__ == "__main__":
    base_dir = Path(__file__).resolve().parent.parent
    video_prueba = base_dir / "workspace" / "prueba.mp4"
    audio_salida = base_dir / "workspace" / "audio_prueba.wav"

    print(f"Extrayendo audio desde: {video_prueba}")
    archivo_generado = extraer_audio_wav(str(video_prueba), str(audio_salida))
    print(f"¡Listo! Audio guardado en: {archivo_generado}")