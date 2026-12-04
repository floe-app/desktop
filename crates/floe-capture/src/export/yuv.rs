//! The encoder pipe carries 4:2:0, not RGBA. ffmpeg would convert each composed
//! frame on a single thread, which held exports to about 50 fps; converting here
//! runs on every core, and the pipe carries 1.5 bytes a pixel instead of 4.
//!
//! Output is limited-range BT.709, with chroma at the H.264 default siting:
//! left-aligned with the even luma columns, halfway between luma rows.
use rayon::prelude::*;

/// Bytes of an even-sized `w`×`h` 4:2:0 frame.
pub(super) fn frame_len(w: usize, h: usize) -> usize {
    w * h + 2 * (w / 2) * (h / 2)
}

const SHIFT: u32 = 16;
fn fixed(v: f64) -> i32 {
    (v * f64::from(1 << SHIFT)).round() as i32
}

/// RGBA `rgba` to limited-range BT.709 4:2:0 `out`, with `w` and `h` even.
pub(super) fn from_rgba(rgba: &[u8], w: usize, h: usize, out: &mut [u8]) {
    let cw = w / 2;
    let (y_plane, chroma) = out[..frame_len(w, h)].split_at_mut(w * h);
    let (u_plane, v_plane) = chroma.split_at_mut(cw * (h / 2));
    let (kr, kb) = (0.2126, 0.0722);
    let kg = 1. - kr - kb;
    let l = 219. / 255.;
    let (yr, yg, yb) = (fixed(kr * l), fixed(kg * l), fixed(kb * l));
    let c = 224. / 255.;
    let (cb_s, cr_s) = (c / (2. * (1. - kb)), c / (2. * (1. - kr)));
    let (ur, ug, ub) = (
        fixed(-kr * cb_s),
        fixed(-kg * cb_s),
        fixed((1. - kb) * cb_s),
    );
    let (vr, vg, vb) = (
        fixed((1. - kr) * cr_s),
        fixed(-kg * cr_s),
        fixed(-kb * cr_s),
    );
    let y_round = (16 << SHIFT) + (1 << (SHIFT - 1));
    let c_round = (128 << (SHIFT + 3)) + (1 << (SHIFT + 2));
    let luma = |p: &[u8; 4]| {
        let y = yr * i32::from(p[0]) + yg * i32::from(p[1]) + yb * i32::from(p[2]) + y_round;
        (y >> SHIFT).clamp(0, 255) as u8
    };
    y_plane
        .par_chunks_mut(2 * w)
        .zip(u_plane.par_chunks_mut(cw))
        .zip(v_plane.par_chunks_mut(cw))
        .enumerate()
        .for_each(|(pair, ((lum, u_row), v_row))| {
            let rows = &rgba[pair * 2 * w * 4..][..2 * w * 4];
            let (top, bottom) = rows.as_chunks::<4>().0.split_at(w);
            let (lum_top, lum_bottom) = lum.split_at_mut(w);
            for (l, p) in lum_top.iter_mut().zip(top) {
                *l = luma(p);
            }
            for (l, p) in lum_bottom.iter_mut().zip(bottom) {
                *l = luma(p);
            }
            // Each column summed over both rows; chroma is [1 2 1] across columns,
            // so 8 × the sample.
            let column = |x: usize| {
                let (a, b) = (&top[x], &bottom[x]);
                [0, 1, 2].map(|k| i32::from(a[k]) + i32::from(b[k]))
            };
            let mut left = column(0);
            for (i, (u_out, v_out)) in u_row.iter_mut().zip(v_row.iter_mut()).enumerate() {
                let mid = column(2 * i);
                let right = column((2 * i + 1).min(w - 1));
                let s = [0, 1, 2].map(|k| left[k] + 2 * mid[k] + right[k]);
                let u = ur * s[0] + ug * s[1] + ub * s[2] + c_round;
                let v = vr * s[0] + vg * s[1] + vb * s[2] + c_round;
                *u_out = (u >> (SHIFT + 3)).clamp(0, 255) as u8;
                *v_out = (v >> (SHIFT + 3)).clamp(0, 255) as u8;
                left = right;
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::program;
    use std::io::Write;
    use std::process::Stdio;

    fn solid(w: usize, h: usize, rgb: [u8; 3]) -> Vec<u8> {
        (0..w * h)
            .flat_map(|_| [rgb[0], rgb[1], rgb[2], 255])
            .collect()
    }

    fn encode(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
        let mut out = vec![0; frame_len(w, h)];
        from_rgba(rgba, w, h, &mut out);
        out
    }

    #[test]
    fn colours_land_on_the_bt709_limited_range_values() {
        // Reference values from the BT.709 matrix scaled to 16-235 / 16-240.
        for (rgb, yuv) in [
            ([0, 0, 0], [16, 128, 128]),
            ([255, 255, 255], [235, 128, 128]),
            ([255, 0, 0], [63, 102, 240]),
            ([0, 255, 0], [173, 42, 26]),
            ([0, 0, 255], [32, 240, 118]),
        ] {
            let frame = encode(&solid(4, 2, rgb), 4, 2);
            assert_eq!([frame[0], frame[8], frame[10]], yuv, "{rgb:?}");
        }
    }

    #[test]
    fn chroma_follows_the_left_sited_filter() {
        // Red in column 2 only: the chroma sample at column 2 takes half of it, its
        // neighbours' samples (columns 0 and 4) a quarter... of nothing, as column 1
        // and 3 are black.
        let (w, h) = (6, 2);
        let mut rgba = solid(w, h, [0, 0, 0]);
        for y in 0..h {
            rgba[(y * w + 2) * 4] = 255;
        }
        let frame = encode(&rgba, w, h);
        let v = &frame[w * h + 3..];
        // Cr of full red is 240; half of the way from 128 is 184.
        assert_eq!([v[0], v[1], v[2]], [128, 184, 128]);
    }

    #[test]
    fn matches_ffmpeg_on_a_smooth_frame() {
        let (w, h) = (128, 72);
        let rgba: Vec<u8> = (0..h)
            .flat_map(|y| {
                (0..w).flat_map(move |x| [(x * 2) as u8, (y * 3) as u8, (255 - x) as u8, 255])
            })
            .collect();
        let mut ffmpeg = program("ffmpeg")
            .args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba"])
            .args(["-video_size", &format!("{w}x{h}"), "-i", "pipe:0"])
            .args([
                "-vf",
                "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
            ])
            .args(["-f", "rawvideo", "pipe:1"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        ffmpeg.stdin.take().unwrap().write_all(&rgba).unwrap();
        let reference = ffmpeg.wait_with_output().unwrap().stdout;
        assert_eq!(reference.len(), frame_len(w, h));
        let ours = encode(&rgba, w, h);
        let worst = |range: std::ops::Range<usize>| {
            range.map(|i| ours[i].abs_diff(reference[i])).max().unwrap()
        };
        assert!(worst(0..w * h) <= 1, "luma differs by {}", worst(0..w * h));
        assert!(
            worst(w * h..ours.len()) <= 2,
            "chroma differs by {}",
            worst(w * h..ours.len())
        );
    }
}
