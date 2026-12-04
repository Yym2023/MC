//! Physics + search core for the pearl TNT calculator.
//!
//! Model verified against Minecraft 1.21.2 server sources:
//!   * `ServerExplosion#hurtEntities`  -> knockback = (1 - dist / (2*radius)) * exposure * dir
//!   * `PrimedTnt#explode`             -> explosion center = pos.y + 0.0625 * height (0.98)
//!   * distance for the attenuation uses the entity *feet* position,
//!     while the push direction uses the entity *eye* position.
//!   * thrown ender pearl tick: `v = (v - 0.03) * 0.99`, `y = y + v`.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AOrd};
use std::sync::Arc;

pub const RADIUS: f64 = 8.0; // explosion power 4.0F -> radius 8.0F, exact in both precisions
// 以下两个常量在游戏里是 float，这里保留 float 精度再升格到 double，
// 以免和游戏/原工具产生 1e-9 级偏差。
pub const PEARL_EYE: f64 = 0.2125f32 as f64; // 0.25F * 0.85F
pub const TNT_EYE: f64 = 0.06125f32 as f64; // 0.98F * 0.0625F
pub const TNT_HALF_WIDTH: f64 = 0.49f32 as f64; // 0.98F / 2
pub const PIXEL: f64 = 1.0 / 16.0;
pub const TARGET_TNT_XZ: f64 = 0.009999990463256836;

const D99F: f64 = 0.99f32 as f64;
const G03F: f64 = 0.03f32 as f64;
const G03D: f64 = 0.03f64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum McVersion {
    Pre1205,
    V1205,
    V1212,
}

impl McVersion {
    pub fn label(self) -> &'static str {
        match self {
            McVersion::Pre1205 => "1.20.5 之前",
            McVersion::V1205 => "1.20.5 ~ 1.21.1",
            McVersion::V1212 => "1.21.2+",
        }
    }

    pub fn all() -> [McVersion; 3] {
        [McVersion::Pre1205, McVersion::V1205, McVersion::V1212]
    }
}

#[inline]
fn next_tick(y: f64, v: f64, ver: McVersion) -> (f64, f64) {
    match ver {
        McVersion::Pre1205 => (y + v, v * D99F - G03F),
        McVersion::V1205 => (y + v, v * D99F - G03D),
        McVersion::V1212 => {
            let nv = (v - G03D) * D99F;
            (y + nv, nv)
        }
    }
}

#[derive(Clone, Debug)]
pub struct Params {
    pub version: McVersion,
    pub pearl_y: f64,
    pub pearl_v: f64,
    pub dest_tnt_y: f64,
    pub error_value: f64,
    pub target_tnt_count: i32,
    pub start_tick: i32,
    pub end_tick: i32,
    pub min_xz: i32,
    pub max_xz: i32,
    /// 偏移网格分母：1 = 整像素，2 = 半像素（锁链那档）
    pub den: i32,
    pub max_y: i32,
    pub max_count: i32,
    pub min_kinetic: f64,
    pub max_kinetic: f64,
    pub output_count: usize,
    pub double_mode: bool,
    pub same_y: bool,
    pub allow_negative_y: bool,
    /// 允许的 X/Z 偏移取值（按 16 取模）；空 = 不限
    pub offset_mods: Vec<i32>,
    /// 允许的 Y 偏移取值（按 16 取模）；空 = 不限
    pub y_mods: Vec<i32>,
    pub threads: usize,
    /// 0 = v1.1.0 算法（±2 配对窗），1 = v1.2.0 算法（闭式目标 + 容差配对），
    /// 2 = v1.2.0α（两段式，只模拟打分最好的前 N 个伙伴），3 = 暴力全枚举
    pub algo: u8,
    /// v1.2.0α 的伙伴截断数（开发者模式可调，默认 3）
    pub alpha_keep: usize,
    /// v1.2.0α 的配对窗口半宽（±span，默认 1）
    pub alpha_span: usize,
    /// 闭式目标数上限（默认 12）
    pub alpha_cap: usize,
    /// 单次上炸时用 AVX2 四路并行模拟（结果逐位一致，仅提速）
    pub use_avx2: bool,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            version: McVersion::V1212,
            pearl_y: 95.0,
            pearl_v: 1.0,
            dest_tnt_y: 250.0,
            error_value: 0.0,
            target_tnt_count: 0,
            start_tick: 3,
            end_tick: 58,
            min_xz: 21,
            max_xz: 64,
            den: 1,
            max_y: 64,
            max_count: 16,
            min_kinetic: 0.0,
            max_kinetic: 1.0,
            output_count: 100,
            double_mode: false,
            same_y: true,
            allow_negative_y: false,
            offset_mods: Vec::new(),
            y_mods: Vec::new(),
            threads: 0,
            algo: 0,
            alpha_keep: 3,
            alpha_span: 1,
            alpha_cap: 12,
            use_avx2: true,
        }
    }
}

/// One TNT group: pixel offsets + even TNT count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Group {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub count: i32,
}

impl Group {
    /// y_view：以「珍珠 Y 的整数部分」为基准的像素偏移（向下为正，同星海版口径）
    pub fn label_with_y(&self, y_view: i32, den: i32) -> String {
        if self.count == 0 {
            "—".to_string()
        } else {
            format!(
                "off({},{},{}) x{}",
                fmt_px(self.x, den),
                y_view,
                fmt_px(self.z, den),
                self.count
            )
        }
    }
}

/// 偏移按分母折算成像素文本：整像素不带小数，半像素保留 .5
pub fn fmt_px(units: i32, den: i32) -> String {
    let den = den.max(1);
    if den == 1 || units % den == 0 {
        format!("{}", units / den)
    } else {
        format!("{:.1}", units as f64 / den as f64)
    }
}

const ZERO_GROUP: Group = Group { x: 0, y: 0, z: 0, count: 0 };

#[derive(Clone, Debug)]
pub struct Solution {
    pub den: i32,
    pub blast_tick: i32,
    pub g1: Group,
    pub g2: Group,
    pub total_delta: f64,
    pub y_before: f64,
    pub v_before: f64,
    pub v_after0: f64,
    pub best_after_tick: i32,
    pub best_y: f64,
    pub best_v: f64,
    pub dist: f64,
    pub target_tnt_delta: f64,
    /// 以 floor(爆炸瞬间的珍珠 Y) 为基准的 Y 像素偏移（向下为正）
    pub y_view1: i32,
    pub y_view2: i32,
}

impl Solution {
    pub fn label1(&self) -> String {
        self.g1.label_with_y(self.y_view1, self.den)
    }

    pub fn label2(&self) -> String {
        self.g2.label_with_y(self.y_view2, self.den)
    }

    pub fn key(&self) -> (i32, u8, u8, u8, u8, u8, u8, u8, u8) {
        // canonical, orientation-free key (x/z swap == mirror symmetry)
        fn canon(g: &Group) -> (u8, u8, u8, u8) {
            let (a, b) = if g.x <= g.z { (g.x, g.z) } else { (g.z, g.x) };
            (
                a.rem_euclid(256) as u8,
                b.rem_euclid(256) as u8,
                g.y.rem_euclid(256) as u8,
                g.count.rem_euclid(256) as u8,
            )
        }
        let a = canon(&self.g1);
        let b = canon(&self.g2);
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        (
            self.blast_tick, a.0, a.1, a.2, a.3, b.0, b.1, b.2, b.3,
        )
    }
}

#[inline]
fn tnt_delta_vy(tnt_x: f64, tnt_y: f64, tnt_z: f64, pearl_y: f64) -> f64 {
    let dx = -tnt_x;
    let dz = -tnt_z;
    let dy = pearl_y - tnt_y;
    let bottom = (dx * dx + dy * dy + dz * dz).sqrt();
    if bottom >= RADIUS {
        return 0.0;
    }
    let dye = pearl_y + PEARL_EYE - tnt_y;
    let eye = (dx * dx + dye * dye + dz * dz).sqrt();
    (1.0 - bottom / RADIUS) * (dye / eye)
}

#[inline]
fn tnt_bottom(off: i32, den: i32) -> f64 {
    off as f64 / den as f64 * PIXEL - TNT_HALF_WIDTH
}

/// Single TNT (count 1) vertical delta-v contribution at the given layout.
/// y_off 为「星海口径」：TNT 底部在 floor(珍珠Y) 之下多少像素（向下为正）
fn single_delta(pearl_y: f64, x: i32, y_off: i32, z: i32, den: i32) -> f64 {
    let tx = tnt_bottom(x, den);
    let tz = tnt_bottom(z, den);
    let ty = pearl_y.floor() - y_off as f64 * PIXEL + TNT_EYE;
    tnt_delta_vy(tx, ty, tz, pearl_y)
}

fn offset_excluded(offset: i32, den: i32) -> bool {
    // 卡不出碰撞箱的位置：偏移 mod 16 像素落在 -1/-2/-6
    let r = (offset as f64 / den as f64).rem_euclid(16.0);
    (r - 15.0).abs() < 1e-9 || (r - 14.0).abs() < 1e-9 || (r - 10.0).abs() < 1e-9
}

#[derive(Clone, Copy, Debug)]
pub struct Sim {
    pub dist: f64,
    pub y: f64,
    pub v: f64,
    pub after_tick: i32,
}

pub struct SimOpts {
    pub min_kinetic: f64,
    pub max_kinetic: f64,
    pub stop_on_neg: bool,
    pub version: McVersion,
}


/// 基准：比较标量 simulate 与 AVX2 4 路并行的耗时，并逐位比对结果。
/// 只用于开发期验证，不进主流程。
pub fn bench_sim(n: usize) -> (f64, f64, bool) {
    let opts = SimOpts {
        min_kinetic: 0.0,
        max_kinetic: 1.0,
        stop_on_neg: true,
        version: McVersion::V1212,
    };
    let y0 = 87.98655723606679;
    let flat = 90.0 + TNT_EYE - PEARL_EYE;
    // 造一批像样的初速（-1 .. 8）
    let mut v0s: Vec<f64> = Vec::with_capacity(n);
    let mut seed = 12345u64;
    for _ in 0..n {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let f = ((seed >> 11) as f64) / ((1u64 << 53) as f64);
        v0s.push(-1.0 + 9.0 * f);
    }

    let t0 = std::time::Instant::now();
    let mut a: Vec<f64> = Vec::with_capacity(n);
    for &v in &v0s {
        a.push(match simulate(y0, v, flat, &opts) {
            Some(s) => s.dist,
            None => f64::INFINITY,
        });
    }
    let scalar = t0.elapsed().as_secs_f64();

    let t1 = std::time::Instant::now();
    let b = unsafe { sim_batch_avx2(y0, &v0s, flat, &opts) };
    let vector = t1.elapsed().as_secs_f64();

    let same = a
        .iter()
        .zip(b.iter())
        .all(|(x, y)| x.to_bits() == y.to_bits());
    (scalar, vector, same)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn sim_batch_avx2(y0: f64, v0s: &[f64], flat: f64, o: &SimOpts) -> Vec<f64> {
    use std::arch::x86_64::*;
    let n = v0s.len();
    let mut out = vec![f64::INFINITY; n];
    if !(is_x86_feature_detected!("avx2") && o.version == McVersion::V1212) {
        for (i, &v) in v0s.iter().enumerate() {
            out[i] = match simulate(y0, v, flat, o) {
                Some(s) => s.dist,
                None => f64::INFINITY,
            };
        }
        return out;
    }
    unsafe {
        let a = _mm256_set1_pd(D99F);
        let g = _mm256_set1_pd(G03D);
        let zero = _mm256_setzero_pd();
        let flat_v = _mm256_set1_pd(flat);
        let y0v = _mm256_set1_pd(y0);
        let mkmin = _mm256_set1_pd(o.min_kinetic);
        let mkmax = _mm256_set1_pd(o.max_kinetic);
        let absmask = _mm256_set1_pd(f64::from_bits(0x7fff_ffff_ffff_ffff));
        let mut i = 0;
        while i + 4 <= n {
            let mut v = _mm256_loadu_pd(v0s.as_ptr().add(i));
            let mut y = y0v;
            // 初始 best：v0 在动能区间内则 |y0-flat|，否则 +inf
            let in_range = _mm256_and_pd(
                _mm256_cmp_pd(v, mkmin, _CMP_GE_OQ),
                _mm256_cmp_pd(v, mkmax, _CMP_LE_OQ),
            );
            let d0 = _mm256_and_pd(_mm256_and_pd(y, absmask), absmask); // 占位，下面覆盖
            let _ = d0;
            let diff = _mm256_sub_pd(y, flat_v);
            let d0v = _mm256_and_pd(diff, absmask);
            let mut best = _mm256_blendv_pd(_mm256_set1_pd(f64::INFINITY), d0v, in_range);
            let mut active = _mm256_cmp_pd(v, zero, _CMP_GE_OQ);
            for _tick in 1..=120 {
                let nv = _mm256_mul_pd(_mm256_sub_pd(v, g), a);
                let ny = _mm256_add_pd(y, nv);
                v = nv;
                y = ny;
                let inr = _mm256_and_pd(
                    _mm256_cmp_pd(v, mkmin, _CMP_GE_OQ),
                    _mm256_cmp_pd(v, mkmax, _CMP_LE_OQ),
                );
                let m = _mm256_and_pd(inr, active);
                let diff = _mm256_sub_pd(y, flat_v);
                let dv = _mm256_and_pd(diff, absmask);
                let better = _mm256_and_pd(m, _mm256_cmp_pd(dv, best, _CMP_LT_OQ));
                best = _mm256_blendv_pd(best, dv, better);
                active = _mm256_and_pd(active, _mm256_cmp_pd(v, zero, _CMP_GE_OQ));
                if _mm256_movemask_pd(active) == 0 {
                    break;
                }
            }
            _mm256_storeu_pd(out.as_mut_ptr().add(i), best);
            i += 4;
        }
        while i < n {
            out[i] = match simulate(y0, v0s[i], flat, o) {
                Some(s) => s.dist,
                None => f64::INFINITY,
            };
            i += 1;
        }
    }
    out
}


/// 4 路 AVX2 批量 simulate：返回每个候选的完整 Sim（含 best_y / best_v / after_tick）。
/// 运算顺序与标量 `simulate` 完全相同，所以结果逐位一致。
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn sim4_avx2(y0: f64, v: [f64; 4], flat: f64, o: &SimOpts) -> [Option<Sim>; 4] {
    use std::arch::x86_64::*;
    let a = _mm256_set1_pd(D99F);
    let g = _mm256_set1_pd(G03D);
    let zero = _mm256_setzero_pd();
    let flat_v = _mm256_set1_pd(flat);
    let y0v = _mm256_set1_pd(y0);
    let mkmin = _mm256_set1_pd(o.min_kinetic);
    let mkmax = _mm256_set1_pd(o.max_kinetic);
    let absmask = _mm256_set1_pd(f64::from_bits(0x7fff_ffff_ffff_ffff));
    let inf = _mm256_set1_pd(f64::INFINITY);

    let mut vv = _mm256_loadu_pd(v.as_ptr());
    let mut yy = y0v;
    let in0 = _mm256_and_pd(
        _mm256_cmp_pd(vv, mkmin, _CMP_GE_OQ),
        _mm256_cmp_pd(vv, mkmax, _CMP_LE_OQ),
    );
    let d0 = _mm256_and_pd(_mm256_sub_pd(yy, flat_v), absmask);
    let mut best = _mm256_blendv_pd(inf, d0, in0);
    let mut by = yy;
    let mut bv = vv;
    let mut bt = _mm256_setzero_pd();
    let mut active = _mm256_cmp_pd(vv, zero, _CMP_GE_OQ);

    for tick in 1..=120 {
        let nv = _mm256_mul_pd(_mm256_sub_pd(vv, g), a);
        let ny = _mm256_add_pd(yy, nv);
        vv = nv;
        yy = ny;
        let inr = _mm256_and_pd(
            _mm256_cmp_pd(vv, mkmin, _CMP_GE_OQ),
            _mm256_cmp_pd(vv, mkmax, _CMP_LE_OQ),
        );
        let m = _mm256_and_pd(inr, active);
        let dv = _mm256_and_pd(_mm256_sub_pd(yy, flat_v), absmask);
        let better = _mm256_and_pd(m, _mm256_cmp_pd(dv, best, _CMP_LT_OQ));
        best = _mm256_blendv_pd(best, dv, better);
        by = _mm256_blendv_pd(by, yy, better);
        bv = _mm256_blendv_pd(bv, vv, better);
        bt = _mm256_blendv_pd(bt, _mm256_set1_pd(tick as f64), better);
        active = _mm256_and_pd(active, _mm256_cmp_pd(vv, zero, _CMP_GE_OQ));
        if _mm256_movemask_pd(active) == 0 {
            break;
        }
    }
    let mut out = [None; 4];
    let mut db = [0.0f64; 4];
    let mut yb = [0.0f64; 4];
    let mut vb = [0.0f64; 4];
    let mut tb = [0.0f64; 4];
    _mm256_storeu_pd(db.as_mut_ptr(), best);
    _mm256_storeu_pd(yb.as_mut_ptr(), by);
    _mm256_storeu_pd(vb.as_mut_ptr(), bv);
    _mm256_storeu_pd(tb.as_mut_ptr(), bt);
    for i in 0..4 {
        if db[i].is_finite() {
            out[i] = Some(Sim {
                dist: db[i],
                y: yb[i],
                v: vb[i],
                after_tick: tb[i] as i32,
            });
        }
    }
    out
}

pub fn simulate(y0: f64, v0: f64, flat: f64, o: &SimOpts) -> Option<Sim> {
    let mut best = Sim {
        dist: f64::INFINITY,
        y: y0,
        v: v0,
        after_tick: 0,
    };
    if v0 >= o.min_kinetic && v0 <= o.max_kinetic {
        best.dist = (y0 - flat).abs();
    }
    let mut y = y0;
    let mut v = v0;
    for tick in 1..=120 {
        let (ny, nv) = next_tick(y, v, o.version);
        y = ny;
        v = nv;
        if v >= o.min_kinetic && v <= o.max_kinetic {
            let d = (y - flat).abs();
            if d < best.dist {
                best.dist = d;
                best.y = y;
                best.v = v;
                best.after_tick = tick;
            }
        }
        if v < 0.0 && o.stop_on_neg {
            break;
        }
    }
    if best.dist.is_finite() {
        Some(best)
    } else {
        None
    }
}

/// Worst-first ordering so the heap can evict the worst solution in O(log n).
struct Worst(Solution);

impl PartialEq for Worst {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Worst {}
impl PartialOrd for Worst {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Worst {
    fn cmp(&self, other: &Self) -> Ordering {
        // biggest == worst, so BinaryHeap::peek() hands back the entry to evict
        self.0
            .dist
            .partial_cmp(&other.0.dist)
            .unwrap_or(Ordering::Equal)
            .then(
                self.0
                    .best_v
                    .partial_cmp(&other.0.best_v)
                    .unwrap_or(Ordering::Equal),
            )
    }
}

fn push_top(heap: &mut BinaryHeap<Worst>, cap: usize, sol: Solution) {
    if cap == 0 {
        return;
    }
    if heap.len() < cap {
        heap.push(Worst(sol));
    } else if let Some(top) = heap.peek() {
        let worse = sol.dist > top.0.dist
            || (sol.dist == top.0.dist && sol.best_v > top.0.best_v);
        if !worse {
            heap.pop();
            heap.push(Worst(sol));
        }
    }
}

#[derive(Clone, Copy)]
struct Cand {
    delta: f64,
    x: i32,
    y: i32,
    z: i32,
    count: i32,
}

pub struct SearchResult {
    pub solutions: Vec<Solution>,
    pub flat_y: f64,
}

fn build_trajectory(p: &Params) -> Vec<(i32, f64, f64)> {
    let mut out = Vec::new();
    let mut y = p.pearl_y;
    let mut v = p.pearl_v;
    for t in 0..=p.end_tick {
        if t >= p.start_tick {
            out.push((t, y, v));
        }
        let (ny, nv) = next_tick(y, v, p.version);
        y = ny;
        v = nv;
    }
    out
}

/// ① 预计算 (x,z) 对的几何量：dx、dz、水平平方、允许的最大 dy。
/// 这些与珍珠 Y 无关，所有 tick 共用一份，省掉每 tick 的重复 sqrt / 半径判断。
struct XzPair {
    x: i32,
    z: i32,
    max_dy_abs: f64,
}

fn xz_pairs(p: &Params) -> Vec<XzPair> {
    let den = p.den.max(1);
    let unit16 = 16 * den;
    let mut out = Vec::new();
    for x in (p.min_xz * den)..=(p.max_xz * den) {
        for z in x..=(p.max_xz * den) {
            if offset_excluded(x, den) || offset_excluded(z, den) {
                continue;
            }
            if den > 1 {
                let realizable = |u: i32| {
                    let px = u as f64 / den as f64;
                    let frac = px - px.floor();
                    frac.abs() < 1e-9 || (px.rem_euclid(16.0) - 6.5).abs() < 1e-9
                };
                if !realizable(x) || !realizable(z) {
                    continue;
                }
            }
            if !p.offset_mods.is_empty()
                && (!p.offset_mods.contains(&x.rem_euclid(unit16).div_euclid(den))
                    || !p.offset_mods.contains(&z.rem_euclid(unit16).div_euclid(den)))
            {
                continue;
            }
            let dx = -tnt_bottom(x, den);
            let dz = -tnt_bottom(z, den);
            let h2 = dx * dx + dz * dz;
            if h2 >= RADIUS * RADIUS {
                continue;
            }
            out.push(XzPair { x, z, max_dy_abs: (RADIUS * RADIUS - h2).sqrt() });
        }
    }
    out
}

fn collect_candidates(p: &Params, pearl_y: f64) -> Vec<Cand> {
    let mut cands: Vec<Cand> = Vec::new();
    let den = p.den.max(1);
    let frac = pearl_y - pearl_y.floor();
    let dy0 = frac - TNT_EYE;
    for pr in &xz_pairs(p) {
        let (x, z) = (pr.x, pr.z);
        {
            // 允许负 Y 动量时，Y 偏移可以是负数——负号表示 TNT 摆在珍珠上方，
            // 爆炸把珍珠往下推。不勾选时仍然只取 0 及以下的（TNT 在珍珠下方）。
            let lo_limit = if p.allow_negative_y { -(p.max_y as f64) } else { 0.0 };
            let min_y = ((-pr.max_dy_abs - dy0) / PIXEL).ceil().max(lo_limit) as i32;
            let max_y = ((pr.max_dy_abs - dy0) / PIXEL).floor().min(p.max_y as f64) as i32;
            if min_y > max_y {
                continue;
            }
            let (lo, hi) = (min_y, max_y);
            for y in lo..=hi {
                if !p.y_mods.is_empty() && !p.y_mods.contains(&y.rem_euclid(16)) {
                    continue;
                }
                let d = single_delta(pearl_y, x, y, z, den);
                if d == 0.0 {
                    continue;
                }
                let keep = if p.same_y && p.double_mode {
                    d > 0.0
                } else if p.allow_negative_y {
                    true
                } else {
                    d > 0.0
                };
                if !keep {
                    continue;
                }
                // 数量档位按需展开：不用负 Y 时所有 delta 都为正，而目标总增量的
                // 硬上限是 max_total ≤ 40，所以超过 40 的数量档位永远配不上，
                // 干脆不生成（以前是先全生成再被 retain 丢掉）。
                // 允许负 Y 时正负两颗可以互相抵消，没法这样截断，保持全展开。
                let c_max = if !p.allow_negative_y && d > 0.0 {
                    ((40.0 / d).floor() as i32).clamp(0, p.max_count)
                } else {
                    p.max_count
                };
                let mut c = 2;
                while c <= c_max {
                    cands.push(Cand {
                        delta: d * c as f64,
                        x,
                        y,
                        z,
                        count: c,
                    });
                    c += 2;
                }
            }
        }
    }
    cands
}

fn target_tnt_delta(p: &Params, pearl_y: f64) -> f64 {
    if p.target_tnt_count <= 0 {
        return 0.0;
    }
    let tnt_y = p.dest_tnt_y + TNT_EYE;
    let single = tnt_delta_vy(TARGET_TNT_XZ, tnt_y, TARGET_TNT_XZ, pearl_y);
    single * p.target_tnt_count as f64
}

fn make_solution(
    p: &Params,
    blast_tick: i32,
    g1: Group,
    g2: Group,
    total: f64,
    y_before: f64,
    v_before: f64,
    sim: Sim,
) -> Solution {
    // 组里的 y 已经是星海口径（相对 floor(爆炸时珍珠Y)，向下为正）
    Solution {
        den: p.den,
        blast_tick,
        y_view1: g1.y,
        y_view2: if g2.count == 0 { 0 } else { g2.y },
        g1,
        g2,
        total_delta: total,
        y_before,
        v_before,
        v_after0: v_before + total,
        best_after_tick: sim.after_tick,
        best_y: sim.y,
        best_v: sim.v,
        dist: sim.dist,
        target_tnt_delta: target_tnt_delta(p, sim.y),
    }
}

/// 在连续域上找“让珍珠最接近平射点”的总增量，作为离散候选的搜索中心。
/// 距离关于总增量在最优值附近单调，所以只需要在它附近挑候选。
/// v1.2.0：闭式求出「让珍珠正好落在 flat 上」的初速，反推需要的总增量。
/// 对每个后续 tick n（1..=120）解一次，得到一组候选目标；比 0.05 粗扫稳得多。
fn ideal_targets(
    p: &Params,
    y0: f64,
    v0: f64,
    flat: f64,
    max_total: f64,
) -> Vec<f64> {
    let a = D99F;
    let oma = 1.0 - a;
    let mut out: Vec<f64> = Vec::new();
    for n in 1..=120i32 {
        let an = a.powi(n);
        let ssum = (1.0 - an) / oma;
        let (beta, alpha) = match p.version {
            McVersion::V1212 => (a * ssum, -G03D * a * (n as f64 - a * ssum) / oma),
            McVersion::V1205 => (ssum, -G03D * (n as f64 - ssum) / oma),
            McVersion::Pre1205 => (ssum, -G03F * (n as f64 - ssum) / oma),
        };
        let v_target = (flat - y0 - alpha) / beta;
        let td = v_target - v0;
        if !td.is_finite() || td < 0.0 || td > max_total {
            continue;
        }
        let vn = an * v_target
            + match p.version {
                McVersion::V1212 => -G03D * a * ssum,
                McVersion::V1205 => -G03D * ssum,
                McVersion::Pre1205 => -G03F * ssum,
            };
        if vn < p.min_kinetic || vn > p.max_kinetic {
            continue;
        }
        out.push(td);
    }
    out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    out
}

fn ideal_total_delta(
    p: &Params,
    opts: &SimOpts,
    y0: f64,
    v0: f64,
    flat: f64,
    max_total: f64,
) -> f64 {
    let min_total = if p.allow_negative_y && !p.same_y { -3.0 } else { 0.0 };
    let mut best_td = min_total;
    let mut best_dist = f64::INFINITY;
    let mut td = min_total;
    while td <= max_total {
        if let Some(sim) = simulate(y0, v0 + td, flat, opts) {
            if sim.dist < best_dist {
                best_dist = sim.dist;
                best_td = td;
            }
        }
        td += 0.05;
    }
    let fine_lo = (best_td - 0.05).max(min_total);
    let fine_hi = (best_td + 0.05).min(max_total);
    let mut td = fine_lo;
    while td <= fine_hi {
        if let Some(sim) = simulate(y0, v0 + td, flat, opts) {
            if sim.dist < best_dist {
                best_td = td;
            }
        }
        td += 0.001;
    }
    best_td
}

fn search_tick(
    p: &Params,
    opts: &SimOpts,
    blast_tick: i32,
    y0: f64,
    v0: f64,
    flat: f64,
    cancel: &AtomicBool,
) -> BinaryHeap<Worst> {
    // keep extra headroom: symmetry duplicates are only removed globally
    let cap = (p.output_count * 8).clamp(1, 20000);
    let mut heap: BinaryHeap<Worst> = BinaryHeap::with_capacity(cap + 1);
    let mut cands = collect_candidates(p, y0);
    if cands.is_empty() {
        return heap;
    }

    // ③ 同一条 v 被多个组合用到时直接取缓存（y0 每 tick 固定，用 v 的位模式做键）
    let mut sim_cache: std::collections::HashMap<u64, Option<Sim>> =
        std::collections::HashMap::new();
    macro_rules! sim_at {
        ($vb:expr) => {{
            let key = ($vb).to_bits();
            if let Some(v) = sim_cache.get(&key) {
                *v
            } else {
                let r = simulate(y0, $vb, flat, opts);
                if sim_cache.len() < (1 << 20) {
                    sim_cache.insert(key, r);
                }
                r
            }
        }};
    }

    if !p.double_mode {
        // 单次上炸可以批量模拟：4 条候选齐步走，逐位结果与标量一致
        #[cfg(target_arch = "x86_64")]
        if p.use_avx2 && is_x86_feature_detected!("avx2") && opts.version == McVersion::V1212 {
            let mut i = 0usize;
            while i < cands.len() {
                if cancel.load(AOrd::Relaxed) {
                    return heap;
                }
                // 收集最多 4 条可用候选
                let mut vbuf = [0.0f64; 4];
                let mut idx = [usize::MAX; 4];
                let mut k = 0usize;
                while i < cands.len() && k < 4 {
                    let c = &cands[i];
                    let vb = v0 + c.delta;
                    let skip = vb <= 0.0 && (!p.allow_negative_y || p.same_y);
                    if !skip {
                        vbuf[k] = vb;
                        idx[k] = i;
                        k += 1;
                    }
                    i += 1;
                }
                if k == 0 {
                    continue;
                }
                let sims = unsafe { sim4_avx2(y0, vbuf, flat, opts) };
                for lane in 0..k {
                    let Some(sim) = sims[lane] else { continue };
                    let c = &cands[idx[lane]];
                    let g = Group { x: c.x, y: c.y, z: c.z, count: c.count };
                    push_top(
                        &mut heap,
                        cap,
                        make_solution(p, blast_tick, g, ZERO_GROUP, c.delta, y0, v0, sim),
                    );
                }
            }
            return heap;
        }

        // single blast: one group only
        for (i, c) in cands.iter().enumerate() {
            if i % 8192 == 0 && cancel.load(AOrd::Relaxed) {
                return heap;
            }
            let total = c.delta;
            let vb = v0 + total;
            if vb <= 0.0 && (!p.allow_negative_y || p.same_y) {
                continue;
            }
            let Some(sim) = sim_at!(vb) else {
                continue;
            };
            let g = Group {
                x: c.x,
                y: c.y,
                z: c.z,
                count: c.count,
            };
            push_top(
                &mut heap,
                cap,
                make_solution(p, blast_tick, g, ZERO_GROUP, total, y0, v0, sim),
            );
        }
        return heap;
    }

    // double blast: estimate the ideal total delta, then pair candidates near it
    let max_delta = cands.iter().fold(0.0_f64, |m, c| m.max(c.delta));
    let max_total = (2.0 * max_delta).clamp(3.0, 40.0);
    let best_td = ideal_total_delta(p, opts, y0, v0, flat, max_total);
    // v1.2.0：闭式目标集（可能多个），v1.1.0 只用单个 best_td
    let mut all_targets: Vec<f64> = if p.algo >= 1 {
        let mut t = ideal_targets(p, y0, v0, flat, max_total);
        if t.is_empty() {
            t.push(best_td);
        }
        t.clone()
    } else {
        vec![best_td]
    };
    all_targets.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    all_targets.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    let targets: Vec<f64> = if p.algo >= 1 {
        let mut t = ideal_targets(p, y0, v0, flat, max_total);
        if t.is_empty() {
            t.push(best_td);
        }
        // 目标太多会拖慢配对：v1.2.0 固定 12 个；
        // v1.2.0α 按本 tick 的候选量自适应——候选多就用更少目标（保时间），
        // 候选少就多铺几个目标（保精度）。
        let cap: usize = p.alpha_cap.max(1);
        if t.len() > cap {
            let mut picked = Vec::with_capacity(cap);
            for i in 0..cap {
                let idx = (i * (t.len() - 1) / (cap - 1).max(1)).min(t.len() - 1);
                picked.push(t[idx]);
            }
            picked.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
            t = picked;
        }
        t
    } else {
        vec![best_td]
    };

    let prune_positive = !p.allow_negative_y || p.same_y;

    let top_target = if p.algo >= 1 {
        targets.last().copied().unwrap_or(best_td)
    } else {
        best_td
    };
    // 下界统计（只计数，不改变结果）：L = |v_after − 最近目标| × beta − EPS
    // 下界剪枝只在 v1.2.0α 里开；v1.2.0 与 v1.1.0 保持不带额外剪枝
    let prune_bound = p.algo == 2;
    const BOUND_EPS: f64 = 4.3e-11;

    // ④ 每条候选都新建 Vec 会把分配器打爆，改成循环外复用一个
    let mut partner_js: Vec<usize> = Vec::new();
    let mut scored: Vec<(f64, usize)> = Vec::new();
    // 预过滤：delta 超出目标区间的候选既当不了 c1，也进不了任何配对窗口。
    // 上界：超过最大目标。下界：小于「最小目标 − 最大目标」——因为另一颗 TNT
    // 的 delta 最多也就是最大目标那么大，再小就凑不回来了（负 Y 模式才有意义）。
    let bottom_target = all_targets.first().copied().unwrap_or(0.0);
    let lo_cut = bottom_target - top_target;
    cands.retain(|c| c.delta <= top_target + 1e-9 && c.delta >= lo_cut - 1e-9);
    if cands.is_empty() {
        return heap;
    }
    cands.sort_unstable_by(|a, b| a.delta.partial_cmp(&b.delta).unwrap_or(Ordering::Equal));

    // when the two groups must share one height, only pair inside the same height bucket
    let by_y: Option<std::collections::BTreeMap<i32, Vec<Cand>>> = if p.same_y {
        let mut m: std::collections::BTreeMap<i32, Vec<Cand>> = std::collections::BTreeMap::new();
        for c in &cands {
            m.entry(c.y).or_default().push(*c);
        }
        Some(m)
    } else {
        None
    };
    let list_delta_min: Option<f64> = if p.same_y {
        None
    } else {
        cands.first().map(|c| c.delta)
    };

    for (i, c1) in cands.iter().enumerate() {
        if i % 2048 == 0 && cancel.load(AOrd::Relaxed) {
            return heap;
        }
        if prune_positive && c1.delta > top_target + 1e-9 {
            break; // 候选按 delta 升序，后面的只会更大
        }
        if p.algo == 2 {
            // 最小的伙伴 + c1 都超过目标上界，后面更没戏
            if let Some(min_d) = list_delta_min {
                if c1.delta + min_d > top_target + 1e-9 {
                    break;
                }
            }
        }
        let list: &[Cand] = match &by_y {
            Some(m) => match m.get(&c1.y) {
                Some(v) => v,
                None => continue,
            },
            None => &cands,
        };
        // 候选按 delta 升序；v1.1.0 取最接近 best_td 的 ±2 条，
        // v1.2.0 / α 对每个闭式目标各取最接近的 ±1 条
        let span: usize = if p.algo >= 1 { p.alpha_span.max(1) } else { 2 };
        // algo==3：暴力——不做任何剪枝，c1 与它之后的所有候选逐一配对（仅用于小范围验证）
        if p.algo == 3 {
            let n_list = list.len();
            for j in 0..n_list {
                let c2 = &list[j];
                if c1.x == c2.x && c1.y == c2.y && c1.z == c2.z && c1.count == c2.count {
                    continue;
                }
                let total = c1.delta + c2.delta;
                if total == 0.0 {
                    continue;
                }
                let vb = v0 + total;
                if vb <= 0.0 && prune_positive {
                    continue;
                }
                let Some(sim) = sim_at!(vb) else {
                    continue;
                };
                let g1 = Group { x: c1.x, y: c1.y, z: c1.z, count: c1.count };
                let g2 = Group { x: c2.x, y: c2.y, z: c2.z, count: c2.count };
                push_top(&mut heap, cap, make_solution(p, blast_tick, g1, g2, total, y0, v0, sim));
            }
            continue;
        }

        // 目标按升序排列 → 由 need = target − c1.delta 得到的下标也是升序，
        // 直接顺序扫、跳过已处理过的下标即可，不用每次都建 Vec。
        let picked: &[f64] = if p.algo >= 1 { &targets } else { std::slice::from_ref(&best_td) };
        let mut last_done: i64 = -1;
        let mut any = false;
        partner_js.clear();
        for &td in picked {
            let need = td - c1.delta;
            let idx = list.partition_point(|c| c.delta < need);
            let a = idx.saturating_sub(span);
            let b = (idx + span).min(list.len().saturating_sub(1));
            for j in a..=b {
                if (j as i64) <= last_done {
                    continue;
                }
                last_done = j as i64;
                partner_js.push(j);
                any = true;
            }
        }
        if !any {
            continue;
        }
        if p.algo == 2 {
            // 两段式：先用「离最近目标还差多少」打分，只保留最好的 3 个伙伴去模拟，
            // 其余目标的窗口只是候选池。simulate 是热点，砍掉它的调用次数最划算。
            scored.clear();
            scored.extend(partner_js
                .iter()
                .map(|&j| {
                    let tot = c1.delta + list[j].delta;
                    let k = targets.partition_point(|t| *t < tot);
                    let near = |i: usize| (targets[i] - tot).abs();
                    let mut best = f64::INFINITY;
                    if k < targets.len() {
                        best = best.min(near(k));
                    }
                    if k > 0 {
                        best = best.min(near(k - 1));
                    }
                    (best, j)
                })
                .map(|x| x));
            scored.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            scored.truncate(p.alpha_keep.max(1));
            partner_js.clear();
            partner_js.extend(scored.iter().map(|(_, j)| *j));
        }
        for &j in partner_js.iter() {
            let c2 = &list[j];
            if c1.x == c2.x && c1.y == c2.y && c1.z == c2.z && c1.count == c2.count {
                continue;
            }
            let total = c1.delta + c2.delta;
            if total == 0.0 {
                continue;
            }
            let vb = v0 + total;
            if vb <= 0.0 && prune_positive {
                continue;
            }
            if prune_bound {
                if let Some(w) = heap.peek() {
                    let thr = w.0.dist;
                    let k = all_targets.partition_point(|t| *t + v0 < vb);
                    let mut best_l = f64::INFINITY;
                    for i in [k.saturating_sub(1), k.min(all_targets.len().saturating_sub(1))] {
                        if let Some(t) = all_targets.get(i) {
                            let l = (vb - (t + v0)).abs() - BOUND_EPS;
                            if l < best_l {
                                best_l = l;
                            }
                        }
                    }
                    if best_l > thr {
                        continue;
                    }
                }
            }
            let Some(sim) = simulate(y0, vb, flat, opts) else {
                continue;
            };
            let g1 = Group {
                x: c1.x,
                y: c1.y,
                z: c1.z,
                count: c1.count,
            };
            let g2 = Group {
                x: c2.x,
                y: c2.y,
                z: c2.z,
                count: c2.count,
            };
            push_top(
                &mut heap,
                cap,
                make_solution(p, blast_tick, g1, g2, total, y0, v0, sim),
            );
        }
    }
    heap
}

pub fn search(p: &Params, cancel: Arc<AtomicBool>, ticks_done: Arc<AtomicUsize>) -> SearchResult {
    let flat = p.dest_tnt_y + TNT_EYE - PEARL_EYE + p.error_value;
    let traj = build_trajectory(p);
    let opts = SimOpts {
        min_kinetic: p.min_kinetic,
        max_kinetic: p.max_kinetic,
        stop_on_neg: !p.allow_negative_y,
        version: p.version,
    };

    let n_threads = if p.threads == 0 {
        std::thread::available_parallelism()
            .map(|v| v.get())
            .unwrap_or(4)
    } else {
        p.threads
    }
    .clamp(1, 64);

    let total_ticks = traj.len();
    let mut heaps: Vec<BinaryHeap<Worst>> = Vec::new();

    // ② 按「大概要枚举多少候选」降序排 tick：并行时大块先跑，减少尾部空等。
    //    代价用每个 (x,z) 对在该 tick 的可用 y 数量 × 数量档位估算，O(pairs)，很便宜。
    let pairs = xz_pairs(p);
    let count_values = (p.max_count / 2).max(0) as usize;
    let mut costs: Vec<(i64, usize)> = traj
        .iter()
        .enumerate()
        .map(|(i, (_, y0, _))| {
            let mut cost = 0i64;
            let frac = y0 - y0.floor();
            for pr in &pairs {
                // 每个 pair 的可用 y 区间（与 valid_y_range 同一套边界）
                let lo_limit = if p.allow_negative_y { -(p.max_y as f64) } else { 0.0 };
                let min_y = ((-pr.max_dy_abs - (frac - TNT_EYE)) / PIXEL).ceil().max(lo_limit) as i64;
                let max_y = (((pr.max_dy_abs - (frac - TNT_EYE)) / PIXEL).floor() as i64).min(p.max_y as i64);
                if max_y >= min_y {
                    cost += (max_y - min_y + 1) * count_values as i64;
                }
            }
            (cost, i)
        })
        .collect();
    costs.sort_by(|a, b| b.0.cmp(&a.0));
    let order: Vec<(i32, f64, f64)> = costs.iter().map(|(_, i)| traj[*i]).collect();

    std::thread::scope(|scope| {
        let chunks: Vec<&[(i32, f64, f64)]> = order.chunks(total_ticks.div_ceil(n_threads).max(1)).collect();
        let mut handles = Vec::new();
        for chunk in chunks {
            let cancel = cancel.clone();
            let ticks_done = ticks_done.clone();
            let p_ref = &*p;
            let opts_ref = &opts;
            handles.push(scope.spawn(move || {
                let mut local: BinaryHeap<Worst> = BinaryHeap::new();
                for (t, y0, v0) in chunk {
                    if cancel.load(AOrd::Relaxed) {
                        break;
                    }
                    let mut h = search_tick(p_ref, opts_ref, *t, *y0, *v0, flat, &cancel);
                    for item in h.drain() {
                        push_top(&mut local, (p_ref.output_count * 8).clamp(1, 20000), item.0);
                    }
                    ticks_done.fetch_add(1, AOrd::Relaxed);
                }
                local
            }));
        }
        for h in handles {
            if let Ok(local) = h.join() {
                heaps.push(local);
            }
        }
    });

    let mut all: Vec<Solution> = Vec::new();
    for h in heaps {
        for item in h.into_vec() {
            all.push(item.0);
        }
    }
    all.sort_by(|a, b| {
        a.dist
            .partial_cmp(&b.dist)
            .unwrap_or(Ordering::Equal)
            .then(a.best_v.partial_cmp(&b.best_v).unwrap_or(Ordering::Equal))
            .then(a.blast_tick.cmp(&b.blast_tick))
    });
    // 旋转/镜像重复固定剔除
    let mut seen = std::collections::HashSet::new();
    all.retain(|s| seen.insert(s.key()));
    all.truncate(p.output_count.max(1));

    SearchResult {
        solutions: all,
        flat_y: flat,
    }
}


/// 导出文本的结尾标记：用来区分「本程序导出的结果文件」和别家格式。
pub const DUMP_MARK: &str = "# pearlcalc-dump v1";

/// 解析本程序导出的结果文本。只认需要的字段，其余忽略。
/// 返回 (结果列表, 是否带结尾标记)。
pub fn parse_dump(text: &str) -> (Vec<Solution>, bool) {
    let marked = text.lines().any(|l| l.trim() == DUMP_MARK);
    // 半像素模式导出的 x/z 会带 .5，靠这一行还原成整数单位
    let den: i32 = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("偏移分母:"))
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(1)
        .clamp(1, 8);
    let mut out = Vec::new();
    let mut cur: Option<Solution> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with("======== 结果") {
            if let Some(sol) = cur.take() {
                out.push(sol);
            }
            cur = Some(Solution {
                den,
                blast_tick: 0,
                g1: Group { x: 0, y: 0, z: 0, count: 0 },
                g2: Group { x: 0, y: 0, z: 0, count: 0 },
                total_delta: 0.0,
                y_before: 0.0,
                v_before: 0.0,
                v_after0: 0.0,
                best_after_tick: 0,
                best_y: 0.0,
                best_v: 0.0,
                dist: f64::INFINITY,
                target_tnt_delta: 0.0,
                y_view1: 0,
                y_view2: 0,
            });
            continue;
        }
        let Some(sol) = cur.as_mut() else { continue };
        if let Some(v) = line.strip_prefix("爆炸 tick:") {
            sol.blast_tick = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("第一组:") {
            if let Some((g, yv)) = parse_group(v, den) {
                sol.g1 = g;
                sol.y_view1 = yv;
            }
        } else if let Some(v) = line.strip_prefix("第二组:") {
            if let Some((g, yv)) = parse_group(v, den) {
                sol.g2 = g;
                sol.y_view2 = yv;
            }
        } else if let Some(v) = line.strip_prefix("总增量:") {
            sol.total_delta = v.trim().parse().unwrap_or(0.0);
        } else if let Some(v) = line.strip_prefix("爆炸前珍珠:") {
            let mut it = v.split(',').map(|p| p.trim());
            if let Some(a) = it.next().and_then(|t| t.strip_prefix("y=")) {
                sol.y_before = a.trim().parse().unwrap_or(0.0);
            }
            if let Some(b) = it.next().and_then(|t| t.strip_prefix("v=")) {
                sol.v_before = b.trim().parse().unwrap_or(0.0);
            }
        } else if let Some(v) = line.strip_prefix("爆炸后 0:") {
            if let Some(a) = v.trim().strip_prefix("v=") {
                sol.v_after0 = a.trim().parse().unwrap_or(0.0);
            }
        } else if let Some(v) = line.strip_prefix("最接近平射点:") {
            for part in v.split(',') {
                let part = part.trim();
                if let Some(x) = part.strip_prefix("afterTick=") {
                    sol.best_after_tick = x.trim().parse().unwrap_or(0);
                } else if let Some(x) = part.strip_prefix("y=") {
                    sol.best_y = x.trim().parse().unwrap_or(0.0);
                } else if let Some(x) = part.strip_prefix("v=") {
                    sol.best_v = x.trim().parse().unwrap_or(0.0);
                } else if let Some(x) = part.strip_prefix("dist=") {
                    sol.dist = x.trim().parse().unwrap_or(f64::INFINITY);
                }
            }
        } else if let Some(v) = line.strip_prefix("目标 TNT Y 轴增量:") {
            sol.target_tnt_delta = v.trim().parse().unwrap_or(0.0);
        }
    }
    if let Some(sol) = cur.take() {
        out.push(sol);
    }
    (out, marked)
}

/// `off(23,-11,56) x10` → (Group, y_view)。x/z 可能带 .5（半像素模式），
/// 乘回 den 变成内部整数单位；y 始终是整像素。
fn parse_group(s: &str, den: i32) -> Option<(Group, i32)> {
    let s = s.trim();
    let rest = s.strip_prefix("off(")?;
    let close = rest.find(')')?;
    let nums: Vec<f64> = rest[..close]
        .split(',')
        .filter_map(|t| t.trim().parse().ok())
        .collect();
    if nums.len() < 3 {
        return None;
    }
    let px = |v: f64| (v * den as f64).round() as i32;
    let count = rest[close + 1..]
        .trim()
        .trim_start_matches('x')
        .trim()
        .parse()
        .unwrap_or(0);
    let y_view = nums[1].round() as i32;
    Some((
        Group { x: px(nums[0]), y: y_view, z: px(nums[2]), count },
        y_view,
    ))
}

pub fn describe_params(p: &Params, flat: f64) -> String {
    format!(
        "MC 版本: {}\n模式: {}{}\n珍珠 Y: {}  珍珠动量: {}\n目的地 TNT Y: {}  平射点误差: {}\n平射点珍珠 Y: {:.6}\n穷举 tick: {} ~ {}\nX/Z 偏移像素: {} ~ {}\nY 向下最大偏移: {} 像素（基准 floor(珍珠Y)）\n每组 TNT 最大数量: {}\n动能范围: {} ~ {}\n目标 TNT 数量: {}\n允许负 Y 动量: {}\n（旋转/镜像重复、偏移减 16 为 -1/-2/-6 的位置固定排除）\n---\n",
        p.version.label(),
        if p.double_mode { "双次上炸" } else { "单次上炸" },
        if p.double_mode && p.same_y { "（两组同高）" } else { "" },
        p.pearl_y,
        p.pearl_v,
        p.dest_tnt_y,
        p.error_value,
        flat,
        p.start_tick,
        p.end_tick,
        p.min_xz,
        p.max_xz,
        p.max_y,
        p.max_count,
        p.min_kinetic,
        p.max_kinetic,
        p.target_tnt_count,
        yesno(p.allow_negative_y),
    )
}

fn yesno(v: bool) -> &'static str {
    if v { "是" } else { "否" }
}


/// 「TNT 全在同一侧」时珍珠的水平飞行估算。
///
/// 把该结果里所有 TNT 都摆到 +x/+z 一侧（各自保留原来的偏移与数量），
/// 水平方向的动量不再互相抵消，珍珠会被推向 -x/-z。
/// 飞行时长取该结果的「到位 tick」（爆炸后到最接近平射点的 tick 数）。
#[derive(Clone, Copy, Debug)]
pub struct SameSideFlight {
    pub ticks: i32,
    /// 水平动量（格/ tick），指向远离 TNT 的一侧
    pub vx: f64,
    pub vz: f64,
    /// 这段时间内累计的水平位移（格）
    pub dist_x: f64,
    pub dist_z: f64,
}

/// 单个 TNT 对珍珠水平动量的贡献（x/z 分量）
fn tnt_delta_h(tnt_x: f64, tnt_y: f64, tnt_z: f64, pearl_y: f64) -> (f64, f64) {
    let dx = -tnt_x;
    let dz = -tnt_z;
    let dy = pearl_y - tnt_y;
    let bottom = (dx * dx + dy * dy + dz * dz).sqrt();
    if bottom >= RADIUS {
        return (0.0, 0.0);
    }
    let dye = pearl_y + PEARL_EYE - tnt_y;
    let eye = (dx * dx + dye * dye + dz * dz).sqrt();
    let att = 1.0 - bottom / RADIUS;
    (att * dx / eye, att * dz / eye)
}

pub fn same_side_flight(s: &Solution) -> SameSideFlight {
    let base = s.y_before.floor();
    let mut vx = 0.0;
    let mut vz = 0.0;
    for g in [s.g1, s.g2] {
        if g.count == 0 {
            continue;
        }
        let ty = base - g.y as f64 * PIXEL + TNT_EYE;
        let tx = tnt_bottom(g.x, s.den);
        let tz = tnt_bottom(g.z, s.den);
        let (dx, dz) = tnt_delta_h(tx, ty, tz, s.y_before);
        vx += dx * g.count as f64;
        vz += dz * g.count as f64;
    }
    let n = s.best_after_tick.max(0) as f64;
    // 每 tick 先乘 0.99 再位移，n tick 累计 = v0 * 0.99 * (1 - 0.99^n) / 0.01
    let factor = if n > 0.0 {
        0.99 * (1.0 - 0.99f64.powf(n)) / 0.01
    } else {
        0.0
    };
    SameSideFlight {
        ticks: s.best_after_tick,
        vx,
        vz,
        dist_x: (vx * factor).abs(),
        dist_z: (vz * factor).abs(),
    }
}

pub fn solution_text(idx: usize, s: &Solution) -> String {
    format!(
        "======== 结果 {} ========\n爆炸 tick: {}\n第一组: {}\n第二组: {}\n总增量: {:.9}\n爆炸前珍珠: y={:.9}, v={:.9}\n爆炸后 0: v={:.9}\n最接近平射点: afterTick={}, y={:.9}, v={:.9}, dist={:.1e}\n目标 TNT Y 轴增量: {:.9}\n",
        idx + 1,
        s.blast_tick,
        s.label1(),
        s.label2(),
        s.total_delta,
        s.y_before,
        s.v_before,
        s.v_after0,
        s.best_after_tick,
        s.best_y,
        s.best_v,
        s.dist,
        s.target_tnt_delta
    )
}
