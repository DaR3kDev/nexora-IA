//! `resumen_ia.json` in the output folder.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;

use crate::ai::moments::Moment;
use crate::ai::whisper::Segment;
use crate::infra::fsx;
use crate::system::profile::Profile;

#[derive(Serialize)]
struct VideoReport<'a> {
    video: &'a Path,
    segmentos: &'a [Segment],
    momentos: &'a [Moment],
}

#[derive(Serialize)]
struct Report<'a> {
    hardware: &'a Profile,
    codificador: &'static str,
    modelo_whisper: &'a str,
    modelo_ia: &'a str,
    videos: Vec<VideoReport<'a>>,
}

pub struct ReportData<'a> {
    pub profile: &'a Profile,
    pub encoder: &'static str,
    pub whisper_model: &'a str,
    pub llm: &'a str,
    pub videos: &'a [PathBuf],
    pub transcripts: &'a [Vec<Segment>],
    pub moments: &'a [Vec<Moment>],
}

pub fn write(output_dir: &Path, d: &ReportData) -> Result<()> {
    let report = Report {
        hardware: d.profile,
        codificador: d.encoder,
        modelo_whisper: d.whisper_model,
        modelo_ia: d.llm,
        videos: d
            .videos
            .iter()
            .zip(d.transcripts)
            .zip(d.moments)
            .map(|((video, segmentos), momentos)| VideoReport {
                video,
                segmentos,
                momentos,
            })
            .collect(),
    };
    fsx::write_json(
        &fsx::free_path(&output_dir.join("resumen_ia.json")),
        &report,
    )
}
