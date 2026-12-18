//! Pairwise structural alignment by the TM-align method, compiled into the
//! program (`D-090`). Paralog-scoring dimension 2 reads its TM-score.
//!
//! The method is Zhang & Skolnick, "TM-align: a protein structure alignment
//! algorithm based on the TM-score", Nucleic Acids Research 33:2302 (2005),
//! in its fast mode, which is what `foldseek easy-search --alignment-type 1`
//! runs. This is an independent implementation in Rust that follows the
//! published procedure and the reference program's constants: five seed
//! alignments (gapless threading, secondary structure, local superposition,
//! secondary structure with the best superposition so far, fragment gapless
//! threading), each refined by dynamic programming over the superposed
//! distances, then a final superposition search.
//!
//! Only C-alpha atoms are read. `tm_aligned` reproduces Foldseek's
//! `alntmscore`: the distance scale is 0.8 wider than the reference program
//! reports with, and the score is divided by the shorter chain's aligned span
//! counted as last position minus first. Both were found by comparing output
//! with the Foldseek binary on real structures, not taken from its source.
//! Measured 2026-12-17: 153 of 156 kinase-domain pairs within 0.001 and the
//! largest difference 0.0012; whole-protein pairs agree less well (`D-090`).
//!
//! # What this is not a clean-room copy of
//!
//! `D-090` records that this was not written from **Foldseek's** GPL source,
//! and that is accurate. It is a narrower claim than it reads as: the numeric
//! constants below are the **Zhang lab reference `TMalign.cpp`'s**, not the
//! 2005 paper's -- the `d8` cut-off, the `d0` floors, the simplification
//! step, the gap penalties, the fragment lengths and jumps, and the
//! secondary-structure distance thresholds are in that program and not in the
//! paper. Whether using them requires its notice to travel with this file is
//! a question for a person, not for this comment, and no notice is carried
//! here or in `packaging/` yet. Say "from the published method" only
//! alongside this paragraph.

// Index arithmetic over several arrays at once reads more plainly as loops
// over indices than as zipped iterators.
#![allow(clippy::needless_range_loop)]

use std::path::Path;

type P = [f64; 3];

/// A rigid motion: `apply` rotates by `u` and then translates by `t`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Xform {
    t: P,
    u: [[f64; 3]; 3],
}

impl Xform {
    const IDENTITY: Self = Self {
        t: [0.0; 3],
        u: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };

    fn apply(&self, p: &P) -> P {
        let u = &self.u;
        [
            self.t[0] + u[0][0] * p[0] + u[0][1] * p[1] + u[0][2] * p[2],
            self.t[1] + u[1][0] * p[0] + u[1][1] * p[1] + u[1][2] * p[2],
            self.t[2] + u[2][0] * p[0] + u[2][1] * p[1] + u[2][2] * p[2],
        ]
    }
}

fn dist2(a: &P, b: &P) -> f64 {
    let (x, y, z) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    x * x + y * y + z * z
}

/// The largest eigenvalue's eigenvector of a symmetric 4x4 matrix, by cyclic
/// Jacobi rotations.
fn top_eigenvector(mut a: [[f64; 4]; 4]) -> [f64; 4] {
    let mut v = [[0.0f64; 4]; 4];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _ in 0..60 {
        let mut off = 0.0;
        for p in 0..4 {
            for q in (p + 1)..4 {
                off += a[p][q] * a[p][q];
            }
        }
        if off < 1e-22 {
            break;
        }
        for p in 0..4 {
            for q in (p + 1)..4 {
                if a[p][q].abs() < 1e-300 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..4 {
                    let (akp, akq) = (a[k][p], a[k][q]);
                    a[k][p] = c * akp - s * akq;
                    a[k][q] = s * akp + c * akq;
                }
                for k in 0..4 {
                    let (apk, aqk) = (a[p][k], a[q][k]);
                    a[p][k] = c * apk - s * aqk;
                    a[q][k] = s * apk + c * aqk;
                }
                for row in v.iter_mut() {
                    let (vp, vq) = (row[p], row[q]);
                    row[p] = c * vp - s * vq;
                    row[q] = s * vp + c * vq;
                }
            }
        }
    }
    let best = (0..4)
        .max_by(|&i, &j| a[i][i].total_cmp(&a[j][j]))
        .unwrap_or(0);
    [v[0][best], v[1][best], v[2][best], v[3][best]]
}

/// The rigid motion that best lays `x` onto `y` in the least-squares sense
/// (Horn's quaternion solution; always a proper rotation).
fn superpose(x: &[P], y: &[P]) -> Xform {
    let n = x.len().min(y.len());
    if n == 0 {
        return Xform::IDENTITY;
    }
    let mut cx = [0.0; 3];
    let mut cy = [0.0; 3];
    for i in 0..n {
        for k in 0..3 {
            cx[k] += x[i][k];
            cy[k] += y[i][k];
        }
    }
    for k in 0..3 {
        cx[k] /= n as f64;
        cy[k] /= n as f64;
    }
    let mut s = [[0.0f64; 3]; 3];
    for i in 0..n {
        for a in 0..3 {
            for b in 0..3 {
                s[a][b] += (x[i][a] - cx[a]) * (y[i][b] - cy[b]);
            }
        }
    }
    let m = [
        [
            s[0][0] + s[1][1] + s[2][2],
            s[1][2] - s[2][1],
            s[2][0] - s[0][2],
            s[0][1] - s[1][0],
        ],
        [
            s[1][2] - s[2][1],
            s[0][0] - s[1][1] - s[2][2],
            s[0][1] + s[1][0],
            s[2][0] + s[0][2],
        ],
        [
            s[2][0] - s[0][2],
            s[0][1] + s[1][0],
            -s[0][0] + s[1][1] - s[2][2],
            s[1][2] + s[2][1],
        ],
        [
            s[0][1] - s[1][0],
            s[2][0] + s[0][2],
            s[1][2] + s[2][1],
            -s[0][0] - s[1][1] + s[2][2],
        ],
    ];
    let q = top_eigenvector(m);
    let norm = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if norm < 1e-12 {
        return Xform {
            t: [cy[0] - cx[0], cy[1] - cx[1], cy[2] - cx[2]],
            ..Xform::IDENTITY
        };
    }
    let (q0, qx, qy, qz) = (q[0] / norm, q[1] / norm, q[2] / norm, q[3] / norm);
    let u = [
        [
            q0 * q0 + qx * qx - qy * qy - qz * qz,
            2.0 * (qx * qy - q0 * qz),
            2.0 * (qx * qz + q0 * qy),
        ],
        [
            2.0 * (qy * qx + q0 * qz),
            q0 * q0 - qx * qx + qy * qy - qz * qz,
            2.0 * (qy * qz - q0 * qx),
        ],
        [
            2.0 * (qz * qx - q0 * qy),
            2.0 * (qz * qy + q0 * qx),
            q0 * q0 - qx * qx - qy * qy + qz * qz,
        ],
    ];
    let r = Xform { t: [0.0; 3], u }.apply(&cx);
    Xform {
        t: [cy[0] - r[0], cy[1] - r[1], cy[2] - r[2]],
        u,
    }
}

/// The distance scales one search runs under.
#[derive(Debug, Clone, Copy)]
struct Scales {
    d0: f64,
    d0_search: f64,
    d0_min: f64,
    score_d8: f64,
    lnorm: f64,
}

impl Scales {
    /// The scales the alignment search uses for two chains.
    fn for_search(xlen: usize, ylen: usize) -> Self {
        let lnorm = xlen.min(ylen) as f64;
        let d0 = if lnorm <= 19.0 {
            0.168
        } else {
            1.24 * (lnorm - 15.0).cbrt() - 1.8
        };
        let d0_min = d0 + 0.8;
        let d0 = d0_min;
        Self {
            d0,
            d0_search: d0.clamp(4.5, 8.0),
            d0_min,
            score_d8: 1.5 * lnorm.powf(0.3) + 3.5,
            lnorm,
        }
    }

    /// The scales the reported score uses when normalised by `len` residues.
    fn for_final(len: usize, score_d8: f64) -> Self {
        let lnorm = len as f64;
        let d0_min = 0.5;
        let d0 = if lnorm <= 21.0 {
            0.5
        } else {
            1.24 * (lnorm - 15.0).cbrt() - 1.8
        };
        // Foldseek reports its scores on the search's wider scale.
        let d0 = d0.max(d0_min) + 0.8;
        Self {
            d0,
            d0_search: d0.clamp(4.5, 8.0),
            d0_min,
            score_d8,
            lnorm,
        }
    }
}

/// Which pairs a score sums over.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Sum {
    /// Only pairs within `score_d8`.
    Within8,
    All,
}

/// The TM-score of superposed pairs, and the indices of pairs within `d`.
fn score_pairs(xt: &[P], y: &[P], d: f64, sum: Sum, sc: &Scales, near: &mut Vec<usize>) -> f64 {
    let n = xt.len();
    let d02 = sc.d0 * sc.d0;
    let cut8 = sc.score_d8 * sc.score_d8;
    let mut inc = 0.0;
    let mut d_tmp = d * d;
    loop {
        near.clear();
        let mut total = 0.0;
        for i in 0..n {
            let di = dist2(&xt[i], &y[i]);
            if di < d_tmp {
                near.push(i);
            }
            if sum == Sum::All || di <= cut8 {
                total += 1.0 / (1.0 + di / d02);
            }
        }
        if near.len() < 3 && n > 3 {
            inc += 1.0;
            let widened = d + inc * 0.5;
            d_tmp = widened * widened;
        } else {
            return total / sc.lnorm;
        }
    }
}

/// Search for the superposition of aligned pairs `x[i]`, `y[i]` with the
/// highest TM-score, seeding from fragments of halving length.
fn search_superposition(
    x: &[P],
    y: &[P],
    simplify_step: usize,
    sum: Sum,
    local_d0_search: f64,
    sc: &Scales,
) -> (f64, Xform) {
    const ITERATIONS: usize = 20;
    const MAX_SEEDS: usize = 6;
    let lali = x.len();
    let mut best = (-1.0, Xform::IDENTITY);
    if lali == 0 {
        return best;
    }
    let l_min = 4.min(lali);
    let mut seeds = Vec::with_capacity(MAX_SEEDS);
    for i in 0..(MAX_SEEDS - 1) {
        let l = lali / (1usize << i);
        if l <= l_min {
            seeds.push(l_min);
            break;
        }
        seeds.push(l);
    }
    if seeds.len() == MAX_SEEDS - 1 && seeds.last() != Some(&l_min) {
        seeds.push(l_min);
    }

    let mut xt = vec![[0.0; 3]; lali];
    let mut near: Vec<usize> = Vec::with_capacity(lali);
    let mut used: Vec<usize> = Vec::with_capacity(lali);
    let mut r1: Vec<P> = Vec::with_capacity(lali);
    let mut r2: Vec<P> = Vec::with_capacity(lali);
    for &l_frag in &seeds {
        let il_max = lali - l_frag;
        let mut i = 0usize;
        loop {
            let xf = superpose(&x[i..i + l_frag], &y[i..i + l_frag]);
            for (o, p) in xt.iter_mut().zip(x) {
                *o = xf.apply(p);
            }
            let score = score_pairs(&xt, y, local_d0_search - 1.0, sum, sc, &mut near);
            if score > best.0 {
                best = (score, xf);
            }
            let d = local_d0_search + 1.0;
            for _ in 0..ITERATIONS {
                r1.clear();
                r2.clear();
                used.clear();
                for &m in &near {
                    r1.push(x[m]);
                    r2.push(y[m]);
                    used.push(m);
                }
                let xf = superpose(&r1, &r2);
                for (o, p) in xt.iter_mut().zip(x) {
                    *o = xf.apply(p);
                }
                let score = score_pairs(&xt, y, d, sum, sc, &mut near);
                if score > best.0 {
                    best = (score, xf);
                }
                if near == used {
                    break;
                }
            }
            if i < il_max {
                i = (i + simplify_step).min(il_max);
            } else {
                break;
            }
        }
    }
    best
}

/// The aligned pairs of a map from `y` positions to `x` positions.
fn pairs(x: &[P], y: &[P], y2x: &[i32]) -> (Vec<P>, Vec<P>) {
    let mut xa = Vec::new();
    let mut ya = Vec::new();
    for (j, &i) in y2x.iter().enumerate() {
        if i >= 0 {
            xa.push(x[i as usize]);
            ya.push(y[j]);
        }
    }
    (xa, ya)
}

fn detailed_search(
    x: &[P],
    y: &[P],
    y2x: &[i32],
    simplify_step: usize,
    local_d0_search: f64,
    sc: &Scales,
) -> (f64, Xform) {
    let (xa, ya) = pairs(x, y, y2x);
    search_superposition(&xa, &ya, simplify_step, Sum::Within8, local_d0_search, sc)
}

/// A quick, unnormalised score for a seed alignment: three superpositions,
/// each on the pairs the last one brought close.
fn quick_score(x: &[P], y: &[P], y2x: &[i32], sc: &Scales) -> (f64, Xform) {
    let (xa, ya) = pairs(x, y, y2x);
    let k = xa.len();
    if k == 0 {
        return (0.0, Xform::IDENTITY);
    }
    let d02 = sc.d0 * sc.d0;
    let total = |xf: &Xform, dis: &mut Vec<f64>| -> f64 {
        dis.clear();
        let mut t = 0.0;
        for i in 0..k {
            let di = dist2(&xf.apply(&xa[i]), &ya[i]);
            dis.push(di);
            t += 1.0 / (1.0 + di / d02);
        }
        t
    };
    let mut dis = Vec::with_capacity(k);
    let first = superpose(&xa, &ya);
    let mut best = (total(&first, &mut dis), first);

    let close = |dis: &[f64], mut cut: f64| -> (Vec<P>, Vec<P>) {
        loop {
            let mut r1 = Vec::new();
            let mut r2 = Vec::new();
            for i in 0..k {
                if dis[i] <= cut {
                    r1.push(xa[i]);
                    r2.push(ya[i]);
                }
            }
            if r1.len() < 3 && k > 3 {
                cut += 0.5;
            } else {
                return (r1, r2);
            }
        }
    };
    let (r1, r2) = close(&dis, sc.d0_search * sc.d0_search);
    if r1.len() != k {
        let second = superpose(&r1, &r2);
        let s2 = total(&second, &mut dis);
        if s2 > best.0 {
            best = (s2, second);
        }
        let (r1, r2) = close(&dis, sc.d0_search * sc.d0_search + 1.0);
        let third = superpose(&r1, &r2);
        let s3 = total(&third, &mut dis);
        if s3 > best.0 {
            best = (s3, third);
        }
    }
    best
}

/// Global alignment with free end gaps, where a gap costs `gap_open` only
/// when it follows a match. `score(i, j)` is for `x[i]` against `y[j]`.
fn align(xlen: usize, ylen: usize, gap_open: f64, score: impl Fn(usize, usize) -> f64) -> Vec<i32> {
    let w = ylen + 1;
    let mut val = vec![0.0f64; (xlen + 1) * w];
    let mut path = vec![false; (xlen + 1) * w];
    for i in 1..=xlen {
        for j in 1..=ylen {
            let d = val[(i - 1) * w + j - 1] + score(i - 1, j - 1);
            let mut h = val[(i - 1) * w + j];
            if path[(i - 1) * w + j] {
                h += gap_open;
            }
            let mut v = val[i * w + j - 1];
            if path[i * w + j - 1] {
                v += gap_open;
            }
            if d >= h && d >= v {
                path[i * w + j] = true;
                val[i * w + j] = d;
            } else {
                val[i * w + j] = if v >= h { v } else { h };
            }
        }
    }
    let mut y2x = vec![-1i32; ylen];
    let (mut i, mut j) = (xlen, ylen);
    while i > 0 && j > 0 {
        if path[i * w + j] {
            y2x[j - 1] = (i - 1) as i32;
            i -= 1;
            j -= 1;
        } else {
            let mut h = val[(i - 1) * w + j];
            if path[(i - 1) * w + j] {
                h += gap_open;
            }
            let mut v = val[i * w + j - 1];
            if path[i * w + j - 1] {
                v += gap_open;
            }
            if v >= h {
                j -= 1;
            } else {
                i -= 1;
            }
        }
    }
    y2x
}

/// Alignment over the distances a superposition leaves.
fn align_superposed(x: &[P], y: &[P], xf: &Xform, d02: f64, gap_open: f64) -> Vec<i32> {
    let xt: Vec<P> = x.iter().map(|p| xf.apply(p)).collect();
    align(x.len(), y.len(), gap_open, |i, j| {
        1.0 / (1.0 + dist2(&xt[i], &y[j]) / d02)
    })
}

/// Secondary structure from C-alpha distances: helix, strand, turn or coil.
fn secondary_structure(x: &[P]) -> Vec<u8> {
    let len = x.len();
    let d = |a: usize, b: usize| dist2(&x[a], &x[b]).sqrt();
    let mut sec = vec![b'C'; len];
    for i in 2..len.saturating_sub(2) {
        let (j1, j2, j3, j4, j5) = (i - 2, i - 1, i, i + 1, i + 2);
        let (d13, d14, d15) = (d(j1, j3), d(j1, j4), d(j1, j5));
        let (d24, d25, d35) = (d(j2, j4), d(j2, j5), d(j3, j5));
        let near = |v: f64, c: f64, delta: f64| (v - c).abs() < delta;
        sec[i] = if near(d15, 6.37, 2.1)
            && near(d14, 5.18, 2.1)
            && near(d25, 5.18, 2.1)
            && near(d13, 5.45, 2.1)
            && near(d24, 5.45, 2.1)
            && near(d35, 5.45, 2.1)
        {
            b'H'
        } else if near(d15, 13.0, 1.42)
            && near(d14, 10.4, 1.42)
            && near(d25, 10.4, 1.42)
            && near(d13, 6.1, 1.42)
            && near(d24, 6.1, 1.42)
            && near(d35, 6.1, 1.42)
        {
            b'E'
        } else if d15 < 8.0 {
            b'T'
        } else {
            b'C'
        };
    }
    // A lone helix or strand residue, then a lone pair, is coil; a one-residue
    // break inside a helix or strand is closed.
    for i in 2..len.saturating_sub(2) {
        let s = sec[i];
        if (s == b'H' || s == b'E')
            && sec[i - 2] != s
            && sec[i - 1] != s
            && sec[i + 1] != s
            && sec[i + 2] != s
        {
            sec[i] = b'C';
        }
    }
    for i in 0..len.saturating_sub(5) {
        for s in *b"HE" {
            if sec[i] != s
                && sec[i + 1] != s
                && sec[i + 2] == s
                && sec[i + 3] == s
                && sec[i + 4] != s
                && sec[i + 5] != s
            {
                sec[i + 2] = b'C';
                sec[i + 3] = b'C';
            }
        }
    }
    for i in 0..len.saturating_sub(2) {
        for s in *b"HE" {
            if sec[i] == s && sec[i + 1] != s && sec[i + 2] == s {
                sec[i + 1] = s;
            }
        }
    }
    sec
}

/// Seed 1: the best gapless threading of one chain along the other.
fn seed_gapless(x: &[P], y: &[P], sc: &Scales) -> Vec<i32> {
    let (xlen, ylen) = (x.len() as i64, y.len() as i64);
    let min_ali = (xlen.min(ylen) / 2).max(5);
    let (n1, n2) = (-ylen + min_ali, xlen - min_ali);
    let map = |k: i64| -> Vec<i32> {
        (0..ylen)
            .map(|j| {
                let i = j + k;
                if i >= 0 && i < xlen { i as i32 } else { -1 }
            })
            .collect()
    };
    let mut best = (-1.0, n1);
    let mut k = n1;
    while k <= n2 {
        let s = quick_score(x, y, &map(k), sc).0;
        if s >= best.0 {
            best = (s, k);
        }
        k += 5;
    }
    map(best.1)
}

/// Seed 3: superpose short and long fragments at a grid of offsets and keep
/// the alignment that scores best.
fn seed_local(x: &[P], y: &[P], sc: &Scales) -> Option<Vec<i32>> {
    let (xlen, ylen) = (x.len(), y.len());
    let d01 = (sc.d0 + 1.5).max(sc.d0_min);
    let d02 = d01 * d01;
    let al = xlen.min(ylen);
    let jump = |len: usize| -> usize {
        let j = if len > 250 {
            45
        } else if len > 200 {
            35
        } else if len > 150 {
            25
        } else {
            15
        };
        (j.min(len / 3) * 5).max(1)
    };
    let (jump1, jump2) = (jump(xlen), jump(ylen));
    let frags = [20.min(al / 3), 100.min(al / 2)];
    let mut best: Option<(f64, Vec<i32>)> = None;
    for &n_frag in &frags {
        if n_frag == 0 || n_frag > xlen || n_frag > ylen {
            continue;
        }
        let (m1, m2) = (xlen - n_frag + 1, ylen - n_frag + 1);
        let mut i = 0;
        while i < m1 {
            let mut j = 0;
            while j < m2 {
                let xf = superpose(&x[i..i + n_frag], &y[j..j + n_frag]);
                let map = align_superposed(x, y, &xf, d02, 0.0);
                let gl = quick_score(x, y, &map, sc).0;
                if best.as_ref().is_none_or(|b| gl > b.0) && gl > 0.0 {
                    best = Some((gl, map));
                }
                j += jump2;
            }
            i += jump1;
        }
    }
    best.map(|b| b.1)
}

/// Seed 4: secondary structure agreement added to the distances the best
/// alignment so far leaves.
fn seed_ss_plus(x: &[P], y: &[P], secx: &[u8], secy: &[u8], y2x0: &[i32], sc: &Scales) -> Vec<i32> {
    let d01 = (sc.d0 + 1.5).max(sc.d0_min);
    let d02 = d01 * d01;
    let (xa, ya) = pairs(x, y, y2x0);
    let xf = superpose(&xa, &ya);
    let xt: Vec<P> = x.iter().map(|p| xf.apply(p)).collect();
    align(x.len(), y.len(), -1.0, |i, j| {
        let s = 1.0 / (1.0 + dist2(&xt[i], &y[j]) / d02);
        if secx[i] == secy[j] { s + 0.5 } else { s }
    })
}

/// The longest run of consecutive residues with no chain break.
fn longest_fragment(x: &[P], dcu0: f64) -> (usize, usize) {
    let len = x.len();
    let fra_min = 8usize;
    let r_min = (len / 3).min(fra_min);
    let mut inc = 0.0;
    let mut cut = dcu0 * dcu0;
    loop {
        let (mut l_max, mut start_max, mut end_max) = (0usize, 0usize, 0usize);
        let (mut j, mut start) = (1usize, 0usize);
        for i in 1..len {
            if dist2(&x[i - 1], &x[i]) < cut {
                j += 1;
                if i == len - 1 {
                    if j > l_max {
                        (l_max, start_max, end_max) = (j, start, i);
                    }
                    j = 1;
                }
            } else {
                if j > l_max {
                    (l_max, start_max, end_max) = (j, start, i - 1);
                }
                j = 1;
                start = i;
            }
        }
        if l_max < r_min {
            inc += 1.0;
            let dcu = dcu0 + 0.1 * inc;
            cut = dcu * dcu;
        } else {
            return (start_max, end_max);
        }
    }
}

/// Seed 5: gapless threading of the longest unbroken fragment.
fn seed_fragment(x: &[P], y: &[P], sc: &Scales) -> Vec<i32> {
    const DCU0: f64 = 4.25;
    const FRA_MIN1: i64 = 3;
    let (xlen, ylen) = (x.len() as i64, y.len() as i64);
    let (xs, xe) = longest_fragment(x, DCU0);
    let (ys, ye) = longest_fragment(y, DCU0);
    let (lx, ly) = (xe - xs + 1, ye - ys + 1);
    let from_x = lx < ly || (lx == ly && xlen <= ylen);
    let mut ifr: Vec<i64> = if from_x {
        (xs..xs + lx.min(ly)).map(|v| v as i64).collect()
    } else {
        (ys..ys + lx.min(ly)).map(|v| v as i64).collect()
    };
    let l0 = xlen.min(ylen);
    if ifr.len() as i64 == l0 {
        let n1 = (l0 as f64 * 0.1) as usize;
        let n2 = (l0 as f64 * 0.89) as usize;
        ifr = ifr[n1..=n2.min(ifr.len() - 1)].to_vec();
    }
    let l_fr = ifr.len() as i64;
    let mut best: (f64, Vec<i32>) = (-1.0, vec![-1; ylen as usize]);
    if from_x {
        let min_ali = ((l_fr.min(ylen) as f64 / 2.5) as i64).max(FRA_MIN1);
        let (n1, n2) = (-ylen + min_ali, l_fr - min_ali);
        let mut k = n1;
        while k <= n2 {
            let map: Vec<i32> = (0..ylen)
                .map(|j| {
                    let i = j + k;
                    if i >= 0 && i < l_fr {
                        ifr[i as usize] as i32
                    } else {
                        -1
                    }
                })
                .collect();
            let s = quick_score(x, y, &map, sc).0;
            if s >= best.0 {
                best = (s, map);
            }
            k += 3;
        }
    } else {
        let min_ali = ((xlen.min(l_fr) as f64 / 2.5) as i64).max(FRA_MIN1);
        let (n1, n2) = (-l_fr + min_ali, xlen - min_ali);
        let mut k = n1;
        while k <= n2 {
            let mut map = vec![-1i32; ylen as usize];
            for j in 0..l_fr {
                let i = j + k;
                if i >= 0 && i < xlen {
                    map[ifr[j as usize] as usize] = i as i32;
                }
            }
            let s = quick_score(x, y, &map, sc).0;
            if s >= best.0 {
                best = (s, map);
            }
            k += 3;
        }
    }
    best.1
}

/// Refine a superposition by alternating alignment and superposition search.
fn refine(
    x: &[P],
    y: &[P],
    start: Xform,
    gaps: &[f64],
    iteration_max: usize,
    sc: &Scales,
) -> (f64, Vec<i32>) {
    let d02 = sc.d0 * sc.d0;
    let mut xf = start;
    let mut best: (f64, Vec<i32>) = (-1.0, vec![-1; y.len()]);
    for &gap_open in gaps {
        let mut old = 0.0;
        for iteration in 0..iteration_max {
            let map = align_superposed(x, y, &xf, d02, gap_open);
            let (xa, ya) = pairs(x, y, &map);
            let (tm, next) = search_superposition(&xa, &ya, 40, Sum::Within8, sc.d0_search, sc);
            xf = next;
            if tm > best.0 {
                best = (tm, map);
            }
            if iteration > 0 && (old - tm).abs() < 0.000001 {
                break;
            }
            old = tm;
        }
    }
    best
}

/// What an alignment of two chains found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TmAlignment {
    /// TM-score normalised by the number of aligned pairs (`alntmscore`).
    pub tm_aligned: f64,
    /// TM-score normalised by the first chain's length.
    pub tm_query: f64,
    /// TM-score normalised by the second chain's length.
    pub tm_target: f64,
    /// Residue pairs aligned within the distance cut-off.
    pub aligned: usize,
    pub query_len: usize,
    pub target_len: usize,
    /// First and last aligned residue of each chain, counted from 1.
    pub query_range: (usize, usize),
    pub target_range: (usize, usize),
}

/// Align two chains given as C-alpha coordinates. `None` when either has
/// fewer than five residues or nothing aligns.
pub fn align_chains(x: &[[f64; 3]], y: &[[f64; 3]]) -> Option<TmAlignment> {
    if x.len() < 5 || y.len() < 5 {
        return None;
    }
    let sc = Scales::for_search(x.len(), y.len());
    let ddcc = if sc.lnorm <= 40.0 { 0.1 } else { 0.4 };
    let d0s = sc.d0_search;
    const FAST_ITERATIONS: usize = 2;
    let gaps_both = [-0.6, 0.0];

    let mut tm_max = -1.0;
    let mut best_map = vec![-1i32; y.len()];
    fn consider(tm: f64, map: &[i32], tm_max: &mut f64, best_map: &mut [i32]) {
        if tm > *tm_max {
            *tm_max = tm;
            best_map.copy_from_slice(map);
        }
    }

    // 1. Gapless threading.
    {
        let map = seed_gapless(x, y, &sc);
        let (tm, xf) = detailed_search(x, y, &map, 40, d0s, &sc);
        consider(tm, &map, &mut tm_max, &mut best_map);
        {
            let (tm, map) = refine(x, y, xf, &gaps_both, FAST_ITERATIONS, &sc);
            consider(tm, &map, &mut tm_max, &mut best_map);
        }
    }

    // 2. Secondary structure.
    let secx = secondary_structure(x);
    let secy = secondary_structure(y);
    {
        let map = align(x.len(), y.len(), -1.0, |i, j| {
            if secx[i] == secy[j] { 1.0 } else { 0.0 }
        });
        let (tm, xf) = detailed_search(x, y, &map, 40, d0s, &sc);
        consider(tm, &map, &mut tm_max, &mut best_map);
        if tm > tm_max * 0.2 {
            let (tm, map) = refine(x, y, xf, &gaps_both, FAST_ITERATIONS, &sc);
            consider(tm, &map, &mut tm_max, &mut best_map);
        }
    }

    // 3. Local superposition.
    if let Some(map) = seed_local(x, y, &sc) {
        let (tm, xf) = detailed_search(x, y, &map, 40, d0s, &sc);
        consider(tm, &map, &mut tm_max, &mut best_map);
        if tm > tm_max * ddcc {
            let (tm, map) = refine(x, y, xf, &gaps_both, 2, &sc);
            consider(tm, &map, &mut tm_max, &mut best_map);
        }
    }

    // 4. Secondary structure with the best superposition so far.
    {
        let seed_from = best_map.clone();
        let map = seed_ss_plus(x, y, &secx, &secy, &seed_from, &sc);
        let (tm, xf) = detailed_search(x, y, &map, 40, d0s, &sc);
        consider(tm, &map, &mut tm_max, &mut best_map);
        if tm > tm_max * ddcc {
            let (tm, map) = refine(x, y, xf, &gaps_both, FAST_ITERATIONS, &sc);
            consider(tm, &map, &mut tm_max, &mut best_map);
        }
    }

    // 5. Fragment gapless threading.
    {
        let map = seed_fragment(x, y, &sc);
        let (tm, xf) = detailed_search(x, y, &map, 40, d0s, &sc);
        consider(tm, &map, &mut tm_max, &mut best_map);
        if tm > tm_max * ddcc {
            let (tm, map) = refine(x, y, xf, &[0.0], 2, &sc);
            consider(tm, &map, &mut tm_max, &mut best_map);
        }
    }

    if best_map.iter().all(|&i| i < 0) {
        return None;
    }

    // The final superposition; only the pairs it brings within the cut-off
    // are scored.
    let (_, xf) = detailed_search(x, y, &best_map, 40, d0s, &sc);
    let mut kept: Vec<(usize, usize)> = Vec::new();
    for (j, &i) in best_map.iter().enumerate() {
        if i >= 0 && dist2(&xf.apply(&x[i as usize]), &y[j]).sqrt() <= sc.score_d8 {
            kept.push((i as usize, j));
        }
    }
    let (Some(&(x_first, y_first)), Some(&(x_last, y_last))) = (kept.first(), kept.last()) else {
        return None;
    };
    let xa: Vec<P> = kept.iter().map(|&(i, _)| x[i]).collect();
    let ya: Vec<P> = kept.iter().map(|&(_, j)| y[j]).collect();
    let aligned = kept.len();
    let score = |len: usize| -> f64 {
        let fin = Scales::for_final(len, sc.score_d8);
        search_superposition(&xa, &ya, 40, Sum::All, fin.d0_search, &fin).0
    };
    // Foldseek's `alntmscore` is normalised by the shorter of the two
    // chains' aligned spans, each counted as last position minus first.
    let span = (x_last - x_first).min(y_last - y_first).max(1);
    Some(TmAlignment {
        tm_aligned: score(span),
        tm_query: score(x.len()),
        tm_target: score(y.len()),
        aligned,
        query_len: x.len(),
        target_len: y.len(),
        query_range: (x_first + 1, x_last + 1),
        target_range: (y_first + 1, y_last + 1),
    })
}

#[derive(Debug, thiserror::Error)]
pub enum TmAlignError {
    #[error("reading {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} has {found} C-alpha atom(s); a comparison needs at least five")]
    TooShort { path: String, found: usize },
    #[error("no residues of {query} and {target} align -- no comparable fold")]
    NoAlignment { query: String, target: String },
}

/// The C-alpha coordinates of the first chain of the first model in a PDB
/// file, one per residue.
pub fn read_ca(path: &Path) -> Result<Vec<[f64; 3]>, TmAlignError> {
    let name = path.display().to_string();
    let text = std::fs::read_to_string(path).map_err(|source| TmAlignError::Io {
        path: name.clone(),
        source,
    })?;
    let mut out = Vec::new();
    let mut chain: Option<u8> = None;
    let mut last_residue: Option<&str> = None;
    for line in text.lines() {
        if line.starts_with("ENDMDL") && !out.is_empty() {
            break;
        }
        let b = line.as_bytes();
        if !line.starts_with("ATOM") || b.len() < 54 || !line.is_char_boundary(54) {
            continue;
        }
        if line[12..16].trim() != "CA" || !(b[16] == b' ' || b[16] == b'A') {
            continue;
        }
        match chain {
            None => chain = Some(b[21]),
            Some(c) if c != b[21] => break,
            Some(_) => {}
        }
        let residue = &line[22..27];
        if last_residue == Some(residue) {
            continue;
        }
        // A coordinate that is not finite is dropped with the residue. Both
        // widening loops in the search compare distances with `<`, which is
        // false for a NaN at every width, so one such atom makes them run
        // without end -- and since `D-091` there is no way to skip the
        // comparison and no timeout around it.
        let coord = |r: std::ops::Range<usize>| {
            line[r].trim().parse::<f64>().ok().filter(|v| v.is_finite())
        };
        if let (Some(px), Some(py), Some(pz)) = (coord(30..38), coord(38..46), coord(46..54)) {
            out.push([px, py, pz]);
            last_residue = Some(residue);
        }
    }
    if out.len() < 5 {
        return Err(TmAlignError::TooShort {
            path: name,
            found: out.len(),
        });
    }
    Ok(out)
}

/// Align the structures in two PDB files.
pub fn align_files(query: &Path, target: &Path) -> Result<TmAlignment, TmAlignError> {
    let x = read_ca(query)?;
    let y = read_ca(target)?;
    align_chains(&x, &y).ok_or_else(|| TmAlignError::NoAlignment {
        query: query.display().to_string(),
        target: target.display().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A helix-like chain: enough shape for the search to have one answer.
    fn chain(n: usize) -> Vec<P> {
        (0..n)
            .map(|i| {
                let a = i as f64 * 100.0f64.to_radians();
                let wobble = ((i * 7) % 5) as f64 * 0.3;
                [
                    2.3 * a.cos() + wobble,
                    2.3 * a.sin() - wobble,
                    1.5 * i as f64 + (i as f64 * 0.13).sin() * 4.0,
                ]
            })
            .collect()
    }

    fn moved(x: &[P]) -> Vec<P> {
        let (c, s) = (0.6f64.cos(), 0.6f64.sin());
        let xf = Xform {
            t: [11.0, -4.0, 7.5],
            u: [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]],
        };
        x.iter().map(|p| xf.apply(p)).collect()
    }

    #[test]
    fn a_superposition_recovers_a_known_rigid_motion() {
        let x = chain(40);
        let y = moved(&x);
        let xf = superpose(&x, &y);
        for (p, q) in x.iter().zip(&y) {
            assert!(dist2(&xf.apply(p), q) < 1e-16);
        }
    }

    #[test]
    fn a_chain_against_its_own_rigid_copy_scores_one() {
        let x = chain(120);
        let a = align_chains(&x, &moved(&x)).unwrap();
        assert_eq!(a.aligned, 120);
        assert!((a.tm_query - 1.0).abs() < 1e-6 && (a.tm_target - 1.0).abs() < 1e-6);
        // Foldseek's convention counts the span as last minus first, one
        // short, so a perfect match reads a little over one. Dimension 2
        // clamps it.
        assert!((a.tm_aligned - 120.0 / 119.0).abs() < 1e-6, "{a:?}");
    }

    #[test]
    fn a_fragment_scores_one_over_what_aligns_and_less_over_the_whole_chain() {
        let x = chain(150);
        let y = moved(&x[30..110]);
        let a = align_chains(&x, &y).unwrap();
        assert_eq!(a.aligned, 80, "{a:?}");
        assert!(a.tm_aligned > 0.999 && a.tm_target > 0.999, "{a:?}");
        assert!(a.tm_query < 0.7, "{a:?}");
    }

    #[test]
    fn too_short_a_chain_has_no_alignment() {
        assert_eq!(align_chains(&chain(4), &chain(50)), None);
    }

    fn pdb(points: &[P], chain_id: char) -> String {
        points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                format!(
                    "ATOM  {:>5}  N   ALA {chain_id}{:>4}    {:>8.3}{:>8.3}{:>8.3}  1.00 90.00           N\n\
                     ATOM  {:>5}  CA  ALA {chain_id}{:>4}    {:>8.3}{:>8.3}{:>8.3}  1.00 90.00           C\n",
                    2 * i + 1,
                    i + 1,
                    p[0] + 1.0,
                    p[1],
                    p[2],
                    2 * i + 2,
                    i + 1,
                    p[0],
                    p[1],
                    p[2],
                )
            })
            .collect()
    }

    #[test]
    fn a_pdb_file_is_read_as_one_c_alpha_per_residue_of_its_first_chain() {
        let dir = tempfile::tempdir().unwrap();
        let x = chain(60);
        let one = dir.path().join("one.pdb");
        std::fs::write(&one, pdb(&x, 'A') + &pdb(&chain(30), 'B')).unwrap();
        let read = read_ca(&one).unwrap();
        assert_eq!(read.len(), 60, "the second chain is not read");
        assert!(dist2(&read[7], &x[7]) < 1e-5);

        let two = dir.path().join("two.pdb");
        std::fs::write(&two, pdb(&moved(&x), 'A')).unwrap();
        let a = align_files(&one, &two).unwrap();
        assert!(a.tm_aligned > 0.999, "{a:?}");
        assert_eq!((a.query_range, a.target_range), ((1, 60), (1, 60)));
    }

    /// Both widening loops compare distances with `<`, which is false for a
    /// NaN at every width, so one such atom used to make the search run
    /// without end -- and since `D-091` there is no switch to skip dimension
    /// 2 and no timeout around it, so one bad cached model wedged every run
    /// of that case.
    #[test]
    fn a_coordinate_that_is_not_a_number_is_dropped_rather_than_searched_for_ever() {
        let dir = tempfile::tempdir().unwrap();
        let x = chain(60);
        let bad = dir.path().join("nan.pdb");
        let mut text = pdb(&x, 'A');
        let line = text.lines().nth(21).unwrap().to_string();
        assert!(line[12..16].trim() == "CA", "{line}");
        let broken = format!(
            "{}{:>8}{:>8}{:>8}{}",
            &line[..30],
            "nan",
            "nan",
            "nan",
            &line[54..]
        );
        text = text.replace(&line, &broken);
        std::fs::write(&bad, &text).unwrap();
        assert_eq!(read_ca(&bad).unwrap().len(), 59, "the residue is dropped");

        let good = dir.path().join("good.pdb");
        std::fs::write(&good, pdb(&moved(&x), 'A')).unwrap();
        // The point of the test is that this returns at all.
        assert!(align_files(&bad, &good).unwrap().tm_aligned > 0.9);
    }

    #[test]
    fn a_file_that_cannot_be_compared_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let short = dir.path().join("short.pdb");
        std::fs::write(&short, pdb(&chain(3), 'A')).unwrap();
        assert!(matches!(
            read_ca(&short),
            Err(TmAlignError::TooShort { found: 3, .. })
        ));
        assert!(matches!(
            read_ca(&dir.path().join("absent.pdb")),
            Err(TmAlignError::Io { .. })
        ));
    }

    /// The cross-check against the Foldseek binary (`D-090`). Needs `foldseek`
    /// on PATH and `DR_TM_STRUCTURES` naming a folder of `*-dom.pdb` files.
    #[test]
    #[ignore = "needs the foldseek binary and a folder of domain structures"]
    fn domain_pairs_score_within_two_thousandths_of_foldseek() {
        let dir = std::path::PathBuf::from(std::env::var("DR_TM_STRUCTURES").unwrap());
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.to_string_lossy().ends_with("-dom.pdb"))
            .collect();
        files.sort();
        assert!(
            files.len() >= 2,
            "no domain structures in {}",
            dir.display()
        );
        let work = tempfile::tempdir().unwrap();
        let mut worst: f64 = 0.0;
        for t in &files[1..] {
            let ours = align_files(&files[0], t).unwrap().tm_aligned;
            let theirs = crate::foldseek::tm_score(&files[0], t, work.path()).unwrap();
            worst = worst.max((ours - theirs).abs());
        }
        assert!(worst <= 0.002, "largest difference {worst:.4}");
    }
}
