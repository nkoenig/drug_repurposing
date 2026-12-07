// Shared by `src/icon.rs` and `build.rs` through `include!`, so it may use
// nothing but `std`.

/// The icon at `size`x`size`, as straight RGBA, 4x4 supersampled.
pub fn rgba(size: u32) -> Vec<u8> {
    // Halyard dark `bg` and the signature cyan.
    const BG: [f32; 3] = [10.0, 11.0, 13.0];
    const CYAN: [f32; 3] = [38.0, 210.0, 238.0];
    let s = size as f32;
    let inside_rounded = |x: f32, y: f32, x0: f32, y0: f32, w: f32, r: f32| -> bool {
        let (x1, y1) = (x0 + w, y0 + w);
        if x < x0 || x > x1 || y < y0 || y > y1 {
            return false;
        }
        let cx = x.clamp(x0 + r, x1 - r);
        let cy = y.clamp(y0 + r, y1 - r);
        (x - cx).powi(2) + (y - cy).powi(2) <= r * r
    };
    let tile = 0.30 * s;
    let gap = 0.08 * s;
    let origin = (s - 2.0 * tile - gap) / 2.0;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (mut bg_cov, mut fg_cov) = (0.0f32, 0.0f32);
            for sy in 0..4 {
                for sx in 0..4 {
                    let x = px as f32 + (sx as f32 + 0.5) / 4.0;
                    let y = py as f32 + (sy as f32 + 0.5) / 4.0;
                    if inside_rounded(x, y, 0.0, 0.0, s, 0.22 * s) {
                        bg_cov += 1.0;
                        let mut on = false;
                        for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let x0 = origin + i as f32 * (tile + gap);
                            let y0 = origin + j as f32 * (tile + gap);
                            on |= inside_rounded(x, y, x0, y0, tile, 0.22 * tile);
                        }
                        if on {
                            fg_cov += 1.0;
                        }
                    }
                }
            }
            let a = bg_cov / 16.0;
            let t = if bg_cov > 0.0 { fg_cov / bg_cov } else { 0.0 };
            for c in 0..3 {
                out.push((BG[c] + (CYAN[c] - BG[c]) * t).round() as u8);
            }
            out.push((a * 255.0).round() as u8);
        }
    }
    out
}
