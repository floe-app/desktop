//! Optional capture encoders: an inventory entry is not a successful device open.
use crate::{
    atomic,
    settings::{Quality, Settings},
    tools::{program, tool},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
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
    VideoToolbox,
}
impl Encoder {
    pub fn name(self) -> &'static str {
        match self {
            Self::Cpu => "libx264",
            Self::Amf => "h264_amf",
            Self::Nvenc => "h264_nvenc",
            Self::Qsv => "h264_qsv",
            Self::VideoToolbox => "h264_videotoolbox",
        }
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
            Self::VideoToolbox => {
                // VideoToolbox global quality increases with quality, unlike CRF.
                // Avoid -q:v because FFmpeg restricts that form to Apple silicon.
                let percent = match quality {
                    Quality::Standard => "55",
                    Quality::High => "75",
                    Quality::Maximum => "95",
                };
                cmd.args([
                    "-allow_sw",
                    "0",
                    "-realtime",
                    "1",
                    "-global_quality",
                    percent,
                ]);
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
pub(crate) fn listing(args: &[&str]) -> String {
    program("ffmpeg")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|r| r.status.success())
        .map(|r| String::from_utf8_lossy(&r.stdout).into_owned())
        .unwrap_or_default()
}
pub(crate) fn names(list: &str, filters: bool) -> Vec<String> {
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
pub(crate) fn finishes(cmd: &mut Command, timeout: Duration) -> bool {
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
    [
        Encoder::Amf,
        Encoder::Nvenc,
        Encoder::Qsv,
        Encoder::VideoToolbox,
    ]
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
        // A cache: a failed write only means FFmpeg is asked again next time. The
        // temporary name is per process, so two Floe instances never share one.
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        if atomic::replace(&path, &tmp, |out| out.write_all(&bytes)).is_err() {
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
    fn videotoolbox_requires_a_working_device_and_respects_cpu_only() {
        let enc = Encoder::VideoToolbox;
        let names = vec![enc.name().to_owned()];
        assert_eq!(select(&names, false, |_| true), enc);
        assert_eq!(select(&names, false, |_| false), Encoder::Cpu);
        assert_eq!(select(&names, true, |_| panic!()), Encoder::Cpu);
        for (q, percent) in Quality::ALL.into_iter().zip(["55", "75", "95"]) {
            let mut cmd = Command::new("ffmpeg");
            enc.hardware_args(&mut cmd, q);
            let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
            assert!(args.ends_with(&[
                "-allow_sw",
                "0",
                "-realtime",
                "1",
                "-global_quality",
                percent
            ]));
        }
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
