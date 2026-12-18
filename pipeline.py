import argparse
import gc
import inspect
import json
import math
from pathlib import Path
import subprocess
import sys
from typing import Any

OLLAMA_TIMEOUT: float | None = 1200.0  # Usa None para sin límite de tiempo
MIN_CLIPS_POR_BLOQUE = 1
MAX_CLIPS_POR_BLOQUE = 2


def _obtener_raiz_base() -> Path:
    """Devuelve la carpeta raíz junto al .exe en PyInstaller o la carpeta del script."""
    if getattr(sys, "frozen", False):
        return Path(sys.executable).resolve().parent
    return Path(__file__).resolve().parent


RAIZ_PROYECTO = _obtener_raiz_base()
CARPETA_CORE = (
    Path(__file__).resolve().parent / "core"
    if (Path(__file__).resolve().parent / "core").exists()
    else RAIZ_PROYECTO / "core"
)
if str(CARPETA_CORE) not in sys.path:
    sys.path.insert(0, str(CARPETA_CORE))

from audio_extractor import extraer_audio_wav
from clip_cutter import cortar_clip, limpiar_nombre_archivo
from moment_finder import buscar_momentos_con_ollama
from transcriber import transcribir_audio

try:
    from hardware_perfil import detectar_perfil_hardware
except ImportError:
    detectar_perfil_hardware = None  # type: ignore[assignment]


def _escribir_progreso(ruta_log: Path, mensaje: str) -> None:
    print(mensaje, flush=True)
    try:
        ruta_log.parent.mkdir(parents=True, exist_ok=True)
        ruta_log.write_text(f"{mensaje}\n", encoding="utf-8")
    except OSError:
        pass


def _obtener_duracion_segundos(ruta_archivo: Path) -> float:
    resultado = subprocess.run(
        [
            "ffprobe",
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            str(ruta_archivo),
        ],
        capture_output=True,
        text=True,
        check=True,
    )
    return float(resultado.stdout.strip())


def _formatear_perfil_hardware(
    perfil: Any,
    modelo_forzado: str | None = None,
) -> str:
    """Genera una línea legible con el hardware detectado y cómo se configura."""
    if perfil is None:
        modelo_txt = modelo_forzado or "por defecto"
        return f"Perfil hardware: sin detectar | Ollama modelo={modelo_txt}"

    modo = str(getattr(perfil, "modo", "cpu"))
    gpu_nombre = getattr(perfil, "gpu_nombre", None)
    vram_mb = getattr(perfil, "vram_mb", None)
    w_dev = getattr(perfil, "whisper_device", "cpu")
    w_comp = getattr(perfil, "whisper_compute_type", "int8")
    num_gpu = getattr(perfil, "ollama_num_gpu", -1)
    modelo_perfil = getattr(perfil, "ollama_modelo", None)
    modelo_efectivo = modelo_forzado or modelo_perfil or "qwen2.5:3b"

    extra_gpu = f" - {gpu_nombre}" if gpu_nombre else ""
    extra_vram = f" ({vram_mb} MB)" if vram_mb is not None else ""
    return (
        f"Perfil hardware: {modo.upper()}{extra_gpu}{extra_vram} | "
        f"Whisper: {w_dev} ({w_comp}) | "
        f"Ollama: modelo={modelo_efectivo}, num_gpu={num_gpu}"
    )


def _llamar_transcribir_audio(ruta_wav: str, perfil: Any = None) -> list[dict]:
    """Llama a transcribir_audio pasando 'perfil' si la función lo admite."""
    firma = inspect.signature(transcribir_audio)
    params = firma.parameters
    acepta_kwargs = any(
        p.kind == inspect.Parameter.VAR_KEYWORD for p in params.values()
    )
    if perfil is not None and ("perfil" in params or acepta_kwargs):
        return transcribir_audio(ruta_wav, perfil=perfil)
    return transcribir_audio(ruta_wav)


def _llamar_moment_finder_bloque(
    segmentos_bloque: list[dict],
    min_clips: int = MIN_CLIPS_POR_BLOQUE,
    max_clips: int = MAX_CLIPS_POR_BLOQUE,
    timeout: float | None = OLLAMA_TIMEOUT,
    perfil: Any = None,
    model: str | None = None,
) -> list[dict]:
    """Invoca buscar_momentos_con_ollama para un bloque pasando perfil y model si los admite."""
    if not segmentos_bloque:
        return []

    firma = inspect.signature(buscar_momentos_con_ollama)
    params = firma.parameters
    acepta_kwargs = any(
        p.kind == inspect.Parameter.VAR_KEYWORD for p in params.values()
    )

    kwargs: dict[str, Any] = {}
    if "timeout" in params or acepta_kwargs:
        kwargs["timeout"] = timeout
    if "min_clips" in params or acepta_kwargs:
        kwargs["min_clips"] = min_clips
    if "max_clips" in params or acepta_kwargs:
        kwargs["max_clips"] = max_clips
    if perfil is not None and ("perfil" in params or acepta_kwargs):
        kwargs["perfil"] = perfil
    if model and ("model" in params or acepta_kwargs):
        kwargs["model"] = model

    resultado = buscar_momentos_con_ollama(segmentos_bloque, **kwargs)
    if not isinstance(resultado, list):
        return []

    return resultado[:max_clips]


def _agregar_momentos_unicos(
    destino: list[dict],
    vistos: set[tuple[float, float, str]],
    nuevos: list[dict],
    inicio_bloque: float,
    fin_bloque: float,
) -> None:
    for m in nuevos:
        if not isinstance(m, dict):
            continue
        try:
            ini = float(m["inicio"])
            fin = float(m["fin"])
        except (KeyError, TypeError, ValueError):
            continue

        if fin <= ini:
            continue

        ini = max(inicio_bloque, min(ini, fin_bloque))
        fin = max(ini, min(fin, fin_bloque))
        if (fin - ini) < 1.0:
            continue

        ini_r = round(ini, 1)
        fin_r = round(fin, 1)
        tit = str(m.get("titulo", "Clip destacado")).strip()
        clave = (ini_r, fin_r, tit.lower())

        if clave not in vistos:
            vistos.add(clave)
            item = dict(m)
            item["inicio"] = round(ini, 2)
            item["fin"] = round(fin, 2)
            item["titulo"] = tit or "Clip destacado"
            destino.append(item)


def _procesar_transcripcion_y_momentos_por_bloques(
    ruta_wav: Path,
    tamano_bloque: float = 600.0,
    ruta_log: Path | None = None,
    timeout: float | None = OLLAMA_TIMEOUT,
    perfil: Any = None,
    modelo_ollama: str | None = None,
) -> tuple[list[dict], list[dict]]:
    duracion_total = _obtener_duracion_segundos(ruta_wav)
    total_bloques = max(1, math.ceil(duracion_total / tamano_bloque))
    tramo_wav = ruta_wav.parent / f"{ruta_wav.stem}_bloque_temp.wav"

    todos_los_segmentos: list[dict] = []
    momentos_combinados: list[dict] = []
    vistos: set[tuple[float, float, str]] = set()

    try:
        for idx in range(total_bloques):
            offset = idx * tamano_bloque
            fin_bloque = min(offset + tamano_bloque, duracion_total)
            msg = (
                f"   -> Bloque {idx + 1}/{total_bloques} "
                f"({offset:.0f}s - {fin_bloque:.0f}s): transcribiendo..."
            )
            if ruta_log:
                _escribir_progreso(ruta_log, msg)
            else:
                print(msg, flush=True)

            subprocess.run(
                [
                    "ffmpeg",
                    "-y",
                    "-ss",
                    str(offset),
                    "-t",
                    str(tamano_bloque),
                    "-i",
                    str(ruta_wav),
                    "-ac",
                    "1",
                    "-ar",
                    "16000",
                    str(tramo_wav),
                ],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.PIPE,
                text=True,
                check=True,
            )

            segmentos_raw = _llamar_transcribir_audio(str(tramo_wav), perfil=perfil)
            segmentos_bloque: list[dict] = []
            for seg in segmentos_raw:
                seg_ajustado = dict(seg)
                if "inicio" in seg_ajustado:
                    seg_ajustado["inicio"] = round(float(seg_ajustado["inicio"]) + offset, 2)
                if "fin" in seg_ajustado:
                    seg_ajustado["fin"] = round(float(seg_ajustado["fin"]) + offset, 2)
                segmentos_bloque.append(seg_ajustado)

            todos_los_segmentos.extend(segmentos_bloque)

            if segmentos_bloque:
                msg_ia = f"   -> Bloque {idx + 1}/{total_bloques}: buscando 1-2 clips con Ollama..."
                if ruta_log:
                    _escribir_progreso(ruta_log, msg_ia)
                else:
                    print(msg_ia, flush=True)

                try:
                    hallazgos = _llamar_moment_finder_bloque(
                        segmentos_bloque,
                        min_clips=MIN_CLIPS_POR_BLOQUE,
                        max_clips=MAX_CLIPS_POR_BLOQUE,
                        timeout=timeout,
                        perfil=perfil,
                        model=modelo_ollama,
                    )
                    _agregar_momentos_unicos(
                        momentos_combinados,
                        vistos,
                        hallazgos,
                        inicio_bloque=offset,
                        fin_bloque=fin_bloque,
                    )
                except Exception as exc:
                    print(
                        f"   [Aviso] Error en Ollama para bloque {idx + 1}/{total_bloques}: {exc}",
                        flush=True,
                    )

            del segmentos_raw
            del segmentos_bloque
            gc.collect()
    finally:
        if tramo_wav.exists():
            tramo_wav.unlink()

    momentos_combinados.sort(key=lambda item: float(item.get("inicio", 0.0)))
    return todos_los_segmentos, momentos_combinados


def procesar_video_a_clips(
    ruta_video: str,
    carpeta_salida: str | None = None,
    limpiar_temp: bool = True,
    modelo_ollama: str | None = None,
) -> list[Path]:
    """Ejecuta el flujo completo: video -> audio -> transcripción y momentos por bloque -> clips."""
    video_path = Path(ruta_video)
    if not video_path.exists():
        raise FileNotFoundError(f"No se encontró el video: {video_path}")

    workspace = RAIZ_PROYECTO / "workspace"
    workspace.mkdir(parents=True, exist_ok=True)

    audio_temp = workspace / f"{video_path.stem}_temp.wav"
    ruta_log = workspace / f"progreso_{video_path.stem}.txt"

    if carpeta_salida:
        salida_clips = Path(carpeta_salida)
    else:
        salida_clips = workspace / f"clips_{video_path.stem}"

    salida_clips.mkdir(parents=True, exist_ok=True)

    perfil_hw = None
    if callable(detectar_perfil_hardware):
        try:
            perfil_hw = detectar_perfil_hardware()
        except Exception as exc:
            print(f"[Aviso] No se pudo detectar perfil de hardware: {exc}", flush=True)

    _escribir_progreso(ruta_log, _formatear_perfil_hardware(perfil_hw, modelo_ollama))
    _escribir_progreso(ruta_log, "=== PASO 1/3: Extrayendo audio con FFmpeg ===")
    extraer_audio_wav(str(video_path), str(audio_temp))

    try:
        _escribir_progreso(
            ruta_log,
            "\n=== PASO 2/3: Transcribiendo y detectando 1-2 clips por bloque ===",
        )
        segmentos, momentos = _procesar_transcripcion_y_momentos_por_bloques(
            audio_temp,
            tamano_bloque=600.0,
            ruta_log=ruta_log,
            timeout=OLLAMA_TIMEOUT,
            perfil=perfil_hw,
            modelo_ollama=modelo_ollama,
        )
        if not segmentos:
            _escribir_progreso(ruta_log, "No se detectó voz en el audio.")
            return []

        if not momentos:
            _escribir_progreso(ruta_log, "Ollama no devolvió momentos válidos.")
            return []

        info_hw = None
        if perfil_hw is not None:
            info_hw = {
                "modo": getattr(perfil_hw, "modo", None),
                "gpu_vendor": getattr(perfil_hw, "gpu_vendor", None),
                "gpu_nombre": getattr(perfil_hw, "gpu_nombre", None),
                "vram_mb": getattr(perfil_hw, "vram_mb", None),
                "whisper_device": getattr(perfil_hw, "whisper_device", None),
                "whisper_compute_type": getattr(perfil_hw, "whisper_compute_type", None),
                "ollama_num_gpu": getattr(perfil_hw, "ollama_num_gpu", None),
                "ollama_modelo": modelo_ollama or getattr(perfil_hw, "ollama_modelo", None),
            }

        reporte_json = salida_clips / "resumen_ia.json"
        reporte_json.write_text(
            json.dumps(
                {
                    "video": str(video_path),
                    "hardware": info_hw,
                    "segmentos": segmentos,
                    "momentos": momentos,
                },
                indent=2,
                ensure_ascii=False,
            ),
            encoding="utf-8",
        )

        _escribir_progreso(
            ruta_log, f"\n=== PASO 3/3: Cortando {len(momentos)} clip(s) con FFmpeg ==="
        )
        clips_creados: list[Path] = []
        for idx, momento in enumerate(momentos, start=1):
            try:
                inicio = float(momento["inicio"])
                fin = float(momento["fin"])
            except (KeyError, TypeError, ValueError):
                print(f"Saltando momento {idx} por tiempos inválidos: {momento}")
                continue

            if fin <= inicio:
                print(f"Saltando momento {idx} porque fin ({fin}) <= inicio ({inicio}).")
                continue

            titulo = str(momento.get("titulo", f"clip_{idx}"))
            nombre_archivo = f"{idx:02d}_{limpiar_nombre_archivo(titulo)}.mp4"
            destino = salida_clips / nombre_archivo

            msg_clip = f"[{idx}/{len(momentos)}] {titulo} ({inicio}s - {fin}s) -> {nombre_archivo}"
            _escribir_progreso(ruta_log, msg_clip)
            cortar_clip(str(video_path), inicio, fin, str(destino))
            clips_creados.append(destino)

        _escribir_progreso(
            ruta_log, f"Proceso terminado. Clips generados: {len(clips_creados)}"
        )
        return clips_creados
    finally:
        if limpiar_temp and audio_temp.exists():
            audio_temp.unlink()
            print(f"\nArchivo temporal eliminado: {audio_temp.name}")
        if limpiar_temp and ruta_log.exists():
            try:
                ruta_log.unlink()
            except OSError:
                pass


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Extractor automático de clips con IA local.")
    parser.add_argument(
        "video",
        nargs="?",
        default=str(RAIZ_PROYECTO / "workspace" / "prueba.mp4"),
        help="Ruta al archivo de video (por defecto: workspace/prueba.mp4)",
    )
    parser.add_argument(
        "-o",
        "--salida",
        default=None,
        help="Carpeta de salida para los clips (opcional)",
    )
    parser.add_argument(
        "--modelo",
        default=None,
        help="Fuerza un modelo de Ollama específico (opcional)",
    )
    parser.add_argument(
        "--mantener-wav",
        action="store_true",
        help="Conserva el archivo .wav temporal en workspace",
    )

    args = parser.parse_args()
    clips = procesar_video_a_clips(
        args.video,
        carpeta_salida=args.salida,
        limpiar_temp=not args.mantener_wav,
        modelo_ollama=args.modelo,
    )
    print(f"\nProceso terminado. Clips generados: {len(clips)}")
