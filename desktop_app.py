from __future__ import annotations

import subprocess
import sys
import threading
import tkinter as tk
from pathlib import Path
from tkinter import filedialog, messagebox
from typing import Optional

import customtkinter as ctk
import cv2
from PIL import Image, ImageTk

# Ajusta estos imports si tus módulos usan otros nombres o rutas
from stylizer import estilizar_split_vertical
from pipeline import procesar_video_a_clips


def _obtener_raiz_base() -> Path:
    """Devuelve la carpeta raíz junto al .exe en PyInstaller o la carpeta del script."""
    if getattr(sys, "frozen", False):
        return Path(sys.executable).resolve().parent
    return Path(__file__).resolve().parent


RAIZ_PROYECTO = _obtener_raiz_base()


class ClipperDesktopApp(ctk.CTk):
    def __init__(self) -> None:
        super().__init__()

        self.title("CLIPPER IA LOCAL")
        self.geometry("980x680")
        ctk.set_appearance_mode("dark")

        self.video_path: Optional[Path] = None
        self.ultima_carpeta_salida: Optional[Path] = None
        self._preview_photo: Optional[ImageTk.PhotoImage] = None

        self._procesando: bool = False
        self._after_progreso_id: Optional[str] = None
        self._ultimo_mensaje_progreso: str = ""
        self._ruta_progreso_actual: Optional[Path] = None

        self.modo_split = ctk.StringVar(value="Sin Split (Normal)")
        self.cam_x = ctk.DoubleVar(value=0.0)
        self.cam_y = ctk.DoubleVar(value=0.0)
        self.cam_w = ctk.DoubleVar(value=1.0)
        self.cam_h = ctk.DoubleVar(value=0.5)
        self.game_x = ctk.DoubleVar(value=0.0)
        self.game_y = ctk.DoubleVar(value=0.5)
        self.game_w = ctk.DoubleVar(value=1.0)
        self.game_h = ctk.DoubleVar(value=0.5)
        self.duracion_max = ctk.StringVar(value="90 seg")

        self._construir_ui()

    def _construir_ui(self) -> None:
        self.grid_columnconfigure(1, weight=1)
        self.grid_rowconfigure(1, weight=1)

        # Panel izquierdo: controles
        panel_izq = ctk.CTkScrollableFrame(self, width=300)
        panel_izq.grid(row=0, column=0, rowspan=2, padx=12, pady=12, sticky="nsew")

        ctk.CTkLabel(
            panel_izq,
            text="CLIPPER IA LOCAL",
            font=ctk.CTkFont(size=20, weight="bold"),
        ).pack(pady=(14, 6))

        self.btn_seleccionar = ctk.CTkButton(
            panel_izq,
            text="Seleccionar video (.mp4)",
            command=self._seleccionar_video,
        )
        self.btn_seleccionar.pack(fill="x", padx=14, pady=6)

        self.lbl_archivo = ctk.CTkLabel(
            panel_izq,
            text="Ningún video seleccionado",
            wraplength=280,
            justify="left",
        )
        self.lbl_archivo.pack(fill="x", padx=14, pady=(0, 10))

        ctk.CTkLabel(panel_izq, text="Modo de exportación:", anchor="w").pack(
            fill="x", padx=14, pady=(4, 2)
        )
        self.menu_modo = ctk.CTkOptionMenu(
            panel_izq,
            values=["Sin Split (Normal)", "Solo sacar clips", "Split 50/50"],
            variable=self.modo_split,
            command=self._on_modo_change,
        )
        ctk.CTkLabel(panel_izq, text="Duración máxima del clip:", anchor="w").pack(
            fill="x", padx=14, pady=(4, 2)
        )
        self.menu_duracion = ctk.CTkOptionMenu(
            panel_izq,
            values=["15 seg", "30 seg", "60 seg", "90 seg"],
            variable=self.duracion_max,
        )
        self.menu_modo.pack(fill="x", padx=14, pady=(0, 10))
        self.menu_duracion.pack(fill="x", padx=14, pady=(0, 10))

        # Controles de coordenadas 50/50
        self.frame_split = ctk.CTkFrame(panel_izq)
        self.frame_split.pack(fill="x", padx=14, pady=6)

        ctk.CTkLabel(
            self.frame_split,
            text="Coordenadas Split 50/50 (0.0 a 1.0)",
            font=ctk.CTkFont(weight="bold"),
        ).pack(pady=(6, 4))

        for texto, var in [
            ("Cam X", self.cam_x),
            ("Cam Y", self.cam_y),
            ("Cam Ancho", self.cam_w),
            ("Cam Alto", self.cam_h),
            ("Game X", self.game_x),
            ("Game Y", self.game_y),
            ("Game Ancho", self.game_w),
            ("Game Alto", self.game_h),
        ]:
            fila = ctk.CTkFrame(self.frame_split, fg_color="transparent")
            fila.pack(fill="x", padx=8, pady=2)
            ctk.CTkLabel(fila, text=texto, width=85, anchor="w").pack(side="left")
            slider = ctk.CTkSlider(
                fila,
                from_=0.0,
                to=1.0,
                variable=var,
                command=lambda _val: self._actualizar_preview(),
            )
            slider.pack(side="right", fill="x", expand=True)

        self.btn_generar = ctk.CTkButton(
            panel_izq,
            text="Generar clips",
            fg_color="#1f6aa5",
            command=self._iniciar_proceso,
        )
        self.btn_generar.pack(fill="x", padx=14, pady=(14, 6))

        self.btn_carpeta = ctk.CTkButton(
            panel_izq,
            text="Abrir carpeta de salida",
            state="disabled",
            command=self.abrir_carpeta_salida,
        )
        self.btn_carpeta.pack(fill="x", padx=14, pady=6)

        self.lbl_estado = ctk.CTkLabel(
            panel_izq,
            text="Estado: Listo",
            wraplength=280,
            justify="left",
        )
        self.lbl_estado.pack(fill="x", padx=14, pady=(10, 4))

        # Panel superior derecho: vista previa
        panel_preview = ctk.CTkFrame(self)
        panel_preview.grid(row=0, column=1, padx=(0, 12), pady=(12, 6), sticky="nsew")

        self.canvas = tk.Canvas(
            panel_preview,
            bg="#141414",
            highlightthickness=0,
            height=340,
        )
        self.canvas.pack(fill="both", expand=True, padx=8, pady=8)

        # Panel inferior derecho: log de consola
        panel_log = ctk.CTkFrame(self)
        panel_log.grid(row=1, column=1, padx=(0, 12), pady=(6, 12), sticky="nsew")

        self.txt_log = ctk.CTkTextbox(panel_log, height=180)
        self.txt_log.pack(fill="both", expand=True, padx=8, pady=8)

        self._on_modo_change(self.modo_split.get())

    def _obtener_ruta_progreso(self, video_path: Path) -> Path:
        return RAIZ_PROYECTO / "workspace" / f"progreso_{video_path.stem}.txt"

    def _iniciar_monitor_progreso(self, ruta_log: Path) -> None:
        self._detener_monitor_progreso()
        self._ruta_progreso_actual = ruta_log
        self._ultimo_mensaje_progreso = ""
        self._poll_progreso()

    def _detener_monitor_progreso(self) -> None:
        if self._after_progreso_id is not None:
            try:
                self.after_cancel(self._after_progreso_id)
            except Exception:
                pass
            self._after_progreso_id = None

    def _poll_progreso(self) -> None:
        if not self._procesando:
            return

        ruta_log = self._ruta_progreso_actual
        if ruta_log and ruta_log.exists():
            try:
                contenido = ruta_log.read_text(encoding="utf-8", errors="replace").strip()
                if contenido:
                    ultima_linea = contenido.splitlines()[-1].strip()
                    if ultima_linea and ultima_linea != self._ultimo_mensaje_progreso:
                        self._ultimo_mensaje_progreso = ultima_linea
                        limpio = ultima_linea.lstrip("-> ").strip()
                        self.lbl_estado.configure(text=f"Estado: {limpio}")
                        self._append_log_directo(ultima_linea)
            except OSError:
                pass

        self._after_progreso_id = self.after(1000, self._poll_progreso)

    def _on_modo_change(self, valor: str) -> None:
        estado = "normal" if valor == "Split 50/50" else "disabled"
        for child in self.frame_split.winfo_children():
            if isinstance(child, ctk.CTkFrame):
                for widget in child.winfo_children():
                    if isinstance(widget, ctk.CTkSlider):
                        widget.configure(state=estado)
        self._actualizar_preview()

    def _seleccionar_video(self) -> None:
        ruta = filedialog.askopenfilename(
            title="Selecciona un video",
            filetypes=[("Archivos de video", "*.mp4 *.mkv *.mov *.avi"), ("Todos", "*.*")],
        )
        if not ruta:
            return
        self.video_path = Path(ruta)
        self.lbl_archivo.configure(text=self.video_path.name)
        self._log(f"Video cargado: {self.video_path}")
        self._actualizar_preview()

    def _actualizar_preview(self) -> None:
        if not self.video_path or not self.video_path.exists():
            return

        cap = cv2.VideoCapture(str(self.video_path))
        ok, frame = cap.read()
        cap.release()
        if not ok or frame is None:
            return

        cw = max(self.canvas.winfo_width(), 320)
        ch = max(self.canvas.winfo_height(), 200)
        rgb = cv2.cvtColor(frame, cv2.COLOR_BGR2RGB)
        img = Image.fromarray(rgb)
        img.thumbnail((cw, ch))

        self._preview_photo = ImageTk.PhotoImage(img)
        self.canvas.delete("all")
        self.canvas.create_image(cw // 2, ch // 2, image=self._preview_photo, anchor="center")

        if self.modo_split.get() == "Split 50/50":
            iw, ih = img.size
            ox = (cw - iw) // 2
            oy = (ch - ih) // 2

            self._dibujar_caja(
                ox, oy, iw, ih,
                self.cam_x.get(), self.cam_y.get(), self.cam_w.get(), self.cam_h.get(),
                "#00e5ff", "CAM",
            )
            self._dibujar_caja(
                ox, oy, iw, ih,
                self.game_x.get(), self.game_y.get(), self.game_w.get(), self.game_h.get(),
                "#ffd000", "GAME",
            )

    def _dibujar_caja(
        self,
        ox: int,
        oy: int,
        iw: int,
        ih: int,
        x: float,
        y: float,
        w: float,
        h: float,
        color: str,
        etiqueta: str,
    ) -> None:
        x1 = ox + int(x * iw)
        y1 = oy + int(y * ih)
        x2 = x1 + int(w * iw)
        y2 = y1 + int(h * ih)
        self.canvas.create_rectangle(x1, y1, x2, y2, outline=color, width=2)
        self.canvas.create_text(x1 + 6, y1 + 12, text=etiqueta, fill=color, anchor="w")

    def _append_log_directo(self, mensaje: str) -> None:
        self.txt_log.insert("end", mensaje + "\n")
        self.txt_log.see("end")

    def _log(self, mensaje: str) -> None:
        self.after(0, lambda m=mensaje: self._append_log_directo(m))

    def _set_estado(self, texto: str) -> None:
        self.after(0, lambda t=texto: self.lbl_estado.configure(text=f"Estado: {t}"))

    def _iniciar_proceso(self) -> None:
        if not self.video_path or not self.video_path.exists():
            messagebox.showwarning("Falta video", "Primero selecciona un video.")
            return

        self._procesando = True
        self.btn_generar.configure(state="disabled")
        self.btn_carpeta.configure(state="disabled")
        self._set_estado("Procesando video con IA local...")
        self._log("Iniciando pipeline...")

        ruta_log = self._obtener_ruta_progreso(self.video_path)
        self._iniciar_monitor_progreso(ruta_log)

        hilo = threading.Thread(target=self._ejecutar_en_hilo, daemon=True)
        hilo.start()

    def _ejecutar_en_hilo(self) -> None:
        try:
            clips_crudos = procesar_video_a_clips(str(self.video_path))
            max_seg = self._obtener_max_seg()
            clips_crudos = self._limitar_duracion_clips(clips_crudos, max_seg=max_seg)
            if not clips_crudos:
                self._log("No se generaron clips.")
                self._set_estado("Finalizado sin clips.")
                return

            carpeta_base = clips_crudos[0].parent
            modo = self.modo_split.get()

            if modo in ("Sin Split (Normal)", "Solo sacar clips"):
                self.ultima_carpeta_salida = carpeta_base
                self._log(f"Listo ({len(clips_crudos)} clips) en: {carpeta_base}")
            else:
                carpeta_split = carpeta_base.parent / f"{carpeta_base.name}_split50"
                carpeta_split.mkdir(parents=True, exist_ok=True)
                self._set_estado("Aplicando formato vertical 50/50...")

                for idx, clip_path in enumerate(clips_crudos, start=1):
                    destino = carpeta_split / clip_path.name
                    self._log(f"[{idx}/{len(clips_crudos)}] Estilizando {clip_path.name}...")
                    estilizar_split_vertical(
                        str(clip_path),
                        str(destino),
                        cam_x=float(self.cam_x.get()),
                        cam_y=float(self.cam_y.get()),
                        cam_w=float(self.cam_w.get()),
                        cam_h=float(self.cam_h.get()),
                        game_x=float(self.game_x.get()),
                        game_y=float(self.game_y.get()),
                        game_w=float(self.game_w.get()),
                        game_h=float(self.game_h.get()),
                    )

                self.ultima_carpeta_salida = carpeta_split
                self._log(f"¡Terminado! Clips 50/50 en: {carpeta_split}")

            self._set_estado("¡Proceso completado!")
            self.after(0, lambda: self.btn_carpeta.configure(state="normal"))
        except Exception as exc:
            err_msg = str(exc)
            self._log(f"ERROR: {err_msg}")
            self._set_estado("Ocurrió un error durante el proceso.")
            self.after(0, lambda m=err_msg: messagebox.showerror("Error", m))
        finally:
            self._procesando = False
            self.after(0, self._detener_monitor_progreso)
            self.after(0, lambda: self.btn_generar.configure(state="normal"))

    def abrir_carpeta_salida(self) -> None:
        if self.ultima_carpeta_salida and self.ultima_carpeta_salida.exists():
            subprocess.Popen(["explorer", str(self.ultima_carpeta_salida)])

    def _obtener_max_seg(self) -> float:
        texto = self.duracion_max.get().replace("seg", "").strip()
        try:
            valor = float(texto)
            return valor if valor > 0 else 90.0
        except ValueError:
            return 90.0

    def _limitar_duracion_clips(self, clips: list[Path], max_seg: float = 90.0) -> list[Path]:
        ajustados: list[Path] = []
        for clip in clips:
            if not clip.exists():
                continue

            probe = subprocess.run(
                [
                    "ffprobe",
                    "-v",
                    "error",
                    "-show_entries",
                    "format=duration",
                    "-of",
                    "default=noprint_wrappers=1:nokey=1",
                    str(clip),
                ],
                capture_output=True,
                text=True,
                check=False,
            )

            try:
                duracion = float(probe.stdout.strip())
            except ValueError:
                ajustados.append(clip)
                continue

            if duracion <= max_seg:
                ajustados.append(clip)
                continue

            recortado = clip.with_name(f"{clip.stem}_{int(max_seg)}s{clip.suffix}")
            self._log(f"Recortando {clip.name} ({duracion:.1f}s -> {max_seg:.0f}s)...")
            subprocess.run(
                [
                    "ffmpeg",
                    "-y",
                    "-i",
                    str(clip),
                    "-t",
                    str(max_seg),
                    "-c",
                    "copy",
                    str(recortado),
                ],
                capture_output=True,
                text=True,
                check=True,
            )
            ajustados.append(recortado)

        return ajustados


if __name__ == "__main__":
    app = ClipperDesktopApp()
    app.mainloop()