//! Optional Windows encoders: an inventory entry is not a successful device open.
use crate::{
    settings::{Quality, Settings},
    tools::{program, tool},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Encoder {
    Cpu,
    Amf,
    Nvenc,
    Qsv,
}
impl Encoder {
    pub fn name(self) -> &'static str {
        match self {
            Self::Cpu => "libx264",
            Self::Amf => "h264_amf",
            Self::Nvenc => "h264_nvenc",
            Self::Qsv => "h264_qsv",
        }
    }
    /// Pixel format an export hands this encoder: libx264 takes planar 4:2:0, the GPU
    /// encoders take NV12, the layout their hardware reads.
    pub fn export_pixel_format(self) -> &'static str {
        match self {
            Self::Cpu => "yuv420p",
            Self::Amf | Self::Nvenc | Self::Qsv => "nv12",
        }
    }
    /// Encoder options for an export at `quality`. The GPU encoders use a constant
    /// quantizer equal to libx264's CRF for that quality and their own quality preset,
    /// so a file looks alike whichever encoder made it.
    pub fn export_args(self, quality: Quality) -> Vec<String> {
        let (crf, preset) = quality.export_crf();
        let q = crf.to_string();
        let best = matches!(quality, Quality::Maximum);
        let codec: &[&str] = &["-c:v", self.name()];
        let options: Vec<&str> = match self {
            // `-threads 0` lets x264 use every core; four threads held 1080p60 to ~44 fps.
            Self::Cpu => vec!["-threads", "0", "-preset", preset, "-crf", &q],
            Self::Amf => {
                let mode = if best { "quality" } else { "balanced" };
                vec![
                    "-quality", mode, "-rc", "cqp", "-qp_i", &q, "-qp_p", &q, "-qp_b", &q,
                ]
            }
            Self::Nvenc => {
                let mode = if best { "p6" } else { "p4" };
                vec!["-preset", mode, "-rc", "constqp", "-qp", &q]
            }
            Self::Qsv => {
                let mode = if best { "slower" } else { "medium" };
                vec!["-preset", mode, "-global_quality", &q]
            }
        };
        codec
            .iter()
            .chain(&options)
            .chain(&["-pix_fmt", self.export_pixel_format()])
            .map(|s| (*s).to_owned())
            .collect()
    }
    pub fn hardware_args(self, cmd: &mut Command, quality: Quality) {
        let qp = quality.capture_crf().to_string();
        cmd.args(["-c:v", self.name(), "-pix_fmt", "nv12"]);
        match self {
            Self::Amf => {
                cmd.args([
                    "-quality", "speed", "-rc", "cqp", "-qp_i", &qp, "-qp_p", &qp, "-qp_b", &qp,
                ]);
            }
            Self::Nvenc => {
                cmd.args(["-preset", "p4", "-rc", "constqp", "-qp", &qp]);
            }
            Self::Qsv => {
                cmd.args(["-preset", "veryfast", "-global_quality", &qp]);
            }
            Self::Cpu => unreachable!("not a hardware encoder"),
        }
    }
}
#[derive(Serialize, Deserialize)]
pub(super) struct Inventory {
    pub version: String,
    binary: std::path::PathBuf,
    pub encoders: Vec<String>,
    pub ddagrab: bool,
    pub encoder: Encoder,
    auto_probed: bool,
}
fn listing(args: &[&str]) -> String {
    program("ffmpeg")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|r| r.status.success())
        .map(|r| String::from_utf8_lossy(&r.stdout).into_owned())
        .unwrap_or_default()
}
fn names(list: &str, filters: bool) -> Vec<String> {
    list.lines()
        .filter_map(|l| {
            let mut cols = l.split_ascii_whitespace();
            let flags = cols.next()?;
            let name = cols.next()?;
            if name == "=" || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                return None;
            }
            let row = if filters {
                (2..=3).contains(&flags.len())
                    && flags.bytes().all(|c| b".TSC".contains(&c))
                    && cols.next()?.contains("->")
            } else {
                flags.len() == 6 && flags.starts_with('V')
            };
            row.then(|| name.to_owned())
        })
        .collect()
}
fn works(encoder: Encoder) -> bool {
    let mut cmd = program("ffmpeg");
    cmd.args([
        "-v",
        "error",
        "-nostdin",
        "-abort_on",
        "empty_output",
        "-f",
        "lavfi",
        "-i",
        "nullsrc=s=320x240:r=30,format=nv12",
        "-an",
        "-frames:v",
        "4",
    ]);
    encoder.hardware_args(&mut cmd, Quality::High);
    cmd.args(["-f", "null", "-"]);
    finishes(&mut cmd, Duration::from_secs(4))
}
fn finishes(cmd: &mut Command, timeout: Duration) -> bool {
    let limit = Instant::now() + timeout;
    let Ok(mut child) = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return s.success(),
            Ok(None) if Instant::now() < limit => thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}
fn select(names: &[String], cpu: bool, mut probe: impl FnMut(Encoder) -> bool) -> Encoder {
    [Encoder::Amf, Encoder::Nvenc, Encoder::Qsv]
        .into_iter()
        .find(|e| !cpu && names.iter().any(|n| n == e.name()) && probe(*e))
        .unwrap_or(Encoder::Cpu)
}
pub(super) fn discover(cpu: bool) -> Inventory {
    let binary = tool("ffmpeg");
    let version = listing(&["-version"])
        .lines()
        .next()
        .unwrap_or("unknown")
        .to_owned();
    let path = Settings::path().map(|p| p.with_file_name("capture-capabilities-v1.json"));
    if version != "unknown"
        && let Some(mut i) = path
            .as_ref()
            .and_then(|p| fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<Inventory>(&b).ok())
        && i.version == version
        && i.binary == binary
        && (cpu || i.auto_probed)
    {
        if cpu {
            i.encoder = Encoder::Cpu;
        }
        return i;
    }
    let enc = listing(&["-hide_banner", "-encoders"]);
    let fil = listing(&["-hide_banner", "-filters"]);
    let encoders = names(&enc, false);
    let encoder = select(&encoders, cpu, works);
    let result = Inventory {
        version,
        binary,
        encoders,
        ddagrab: names(&fil, true).iter().any(|s| s == "ddagrab"),
        encoder,
        auto_probed: !cpu,
    };
    if result.version != "unknown"
        && !enc.is_empty()
        && !fil.is_empty()
        && let Some(path) = path
        && let Some(dir) = path.parent()
        && fs::create_dir_all(dir).is_ok()
        && let Ok(bytes) = serde_json::to_vec(&result)
    {
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        if fs::write(&tmp, bytes).is_ok() {
            let _ = fs::rename(&tmp, path);
            let _ = fs::remove_file(tmp);
        }
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listing_rows_not_descriptions_and_probe_order() {
        let mut enc = names(include_str!("../tests/fixtures/encoders-linux.txt"), false);
        assert!(enc.iter().any(|e| e == "libx264"));
        assert!(!enc.iter().any(|e| e == "aac"));
        let fil = names(include_str!("../tests/fixtures/filters-linux.txt"), true);
        assert!(fil.iter().any(|s| s == "hwdownload"));
        assert_eq!(
            names(
                " .. ddagrab |->V Desktop Duplication\r\n .. = Slice threads",
                true
            ),
            ["ddagrab"]
        );
        enc.extend(["h264_amf".into(), "h264_nvenc".into(), "h264_qsv".into()]);
        let mut calls = vec![];
        assert_eq!(
            select(&enc, false, |e| {
                calls.push(e);
                e == Encoder::Qsv
            }),
            Encoder::Qsv
        );
        assert_eq!(calls, [Encoder::Amf, Encoder::Nvenc, Encoder::Qsv]);
        assert_eq!(select(&enc, true, |_| panic!()), Encoder::Cpu);
        assert_eq!(select(&enc, false, |_| false), Encoder::Cpu);
    }
    #[test]
    fn export_args_pick_each_encoders_own_quality_controls() {
        let args = |e: Encoder, q| e.export_args(q).join(" ");
        assert_eq!(
            args(Encoder::Cpu, Quality::High),
            "-c:v libx264 -threads 0 -preset veryfast -crf 18 -pix_fmt yuv420p"
        );
        assert_eq!(
            args(Encoder::Amf, Quality::High),
            "-c:v h264_amf -quality balanced -rc cqp -qp_i 18 -qp_p 18 -qp_b 18 -pix_fmt nv12"
        );
        assert_eq!(
            args(Encoder::Nvenc, Quality::Maximum),
            "-c:v h264_nvenc -preset p6 -rc constqp -qp 14 -pix_fmt nv12"
        );
        assert_eq!(
            args(Encoder::Qsv, Quality::Standard),
            "-c:v h264_qsv -preset medium -global_quality 24 -pix_fmt nv12"
        );
    }
    #[cfg(unix)]
    #[test]
    fn hanging_probe_is_killed() {
        let start = Instant::now();
        assert!(!finishes(
            Command::new("sleep").arg("30"),
            Duration::from_millis(40)
        ));
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
