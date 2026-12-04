#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod blocks;
mod java;
mod renderer;
mod core;
mod litematic;

use core::{McVersion, Params, SearchResult, Solution};
use eframe::egui;
use egui::{Color32, FontFamily, FontId, RichText, Rounding, Stroke};
use std::os::windows::process::CommandExt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;

// ---------------------------------------------------------------- identity
const APP_NAME: &str = "珍珠上炸计算器";
/// lite 版：编译时定义 PEARL_LITE 即关闭结果预览（不依赖本机 Java 的那条渲染链）
const LITE: bool = option_env!("PEARL_LITE").is_some();
const APP_VERSION: &str = if LITE { "v1.2.0-lite" } else { "v1.2.0" };
/// 正式版标记（窗口标题 / 顶栏 / 关于行都带上）
fn app_title() -> String {
    format!("{APP_NAME} {APP_VERSION}")
}


/// 本地数据目录：%LOCALAPPDATA%\pearl-tnt-calculator（拿不到就退到 TEMP）
fn data_dir() -> std::path::PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("pearl-tnt-calculator")
}


/// 默认保存路径：桌面\<月-日-秒>-pearlup.litematic
fn default_save_path() -> String {
    let stamp = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", "Get-Date -Format 'MM-dd-ss'"])
        .creation_flags(0x0800_0000)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "pearlup".to_string());
    let dir = std::env::var_os("USERPROFILE")
        .map(std::path::PathBuf::from)
        .map(|p| p.join("Desktop"))
        .filter(|p| p.exists())
        .unwrap_or_else(|| data_dir().join("preview"));
    dir.join(format!("{stamp}-pearlup.litematic"))
        .display()
        .to_string()
}

// ---------------------------------------------------------------- palette
#[derive(Clone, Copy)]
struct Palette {
    dark: bool,
    bg: Color32,
    card: Color32,
    card_border: Color32,
    input_bg: Color32,
    input_border: Color32,
    hover: Color32,
    hovered_border: Color32,
    active_bg: Color32,
    text: Color32,
    muted: Color32,
    dim: Color32,
    accent: Color32,
    ok: Color32,
    warn: Color32,
    row_sel: Color32,
    topbar: Color32,
    zebra: Color32,
    sel_bg: Color32,
    faint: Color32,
    window: Color32,
}

impl Palette {
    const fn dark() -> Self {
        Self {
            dark: true,
            bg: Color32::from_rgb(0x0B, 0x0C, 0x0F),
            card: Color32::from_rgb(0x14, 0x15, 0x19),
            card_border: Color32::from_rgb(0x26, 0x28, 0x2F),
            input_bg: Color32::from_rgb(0x1B, 0x1C, 0x22),
            input_border: Color32::from_rgb(0x2E, 0x30, 0x39),
            hover: Color32::from_rgb(0x22, 0x24, 0x2B),
            hovered_border: Color32::from_rgb(0x45, 0x48, 0x54),
            active_bg: Color32::from_rgb(0x2A, 0x2D, 0x36),
            text: Color32::from_rgb(0xE7, 0xE8, 0xEB),
            muted: Color32::from_rgb(0x8B, 0x8E, 0x97),
            dim: Color32::from_rgb(0x5F, 0x63, 0x6C),
            accent: Color32::from_rgb(0x4E, 0x7C, 0xFF),
            ok: Color32::from_rgb(0x5A, 0xD8, 0x9A),
            warn: Color32::from_rgb(0xFF, 0x8A, 0x6B),
            row_sel: Color32::from_rgb(0x1E, 0x27, 0x3D),
            topbar: Color32::from_rgb(0x0E, 0x0F, 0x13),
            zebra: Color32::from_rgb(0x10, 0x11, 0x15),
            sel_bg: Color32::from_rgb(0x2A, 0x3E, 0x70),
            faint: Color32::from_rgb(0x1A, 0x1B, 0x20),
            window: Color32::from_rgb(0x16, 0x17, 0x1C),
        }
    }

    const fn light() -> Self {
        Self {
            dark: false,
            bg: Color32::from_rgb(0xF4, 0xF5, 0xF7),
            card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            card_border: Color32::from_rgb(0xDC, 0xE0, 0xE8),
            input_bg: Color32::from_rgb(0xF3, 0xF4, 0xF7),
            input_border: Color32::from_rgb(0xC6, 0xCB, 0xD5),
            hover: Color32::from_rgb(0xE8, 0xEB, 0xF1),
            hovered_border: Color32::from_rgb(0x9A, 0xA3, 0xB2),
            active_bg: Color32::from_rgb(0xE2, 0xE6, 0xEE),
            text: Color32::from_rgb(0x1B, 0x1D, 0x22),
            muted: Color32::from_rgb(0x5D, 0x62, 0x70),
            dim: Color32::from_rgb(0x8F, 0x94, 0x9E),
            accent: Color32::from_rgb(0x25, 0x63, 0xEB),
            ok: Color32::from_rgb(0x0E, 0x9F, 0x6E),
            warn: Color32::from_rgb(0xC2, 0x41, 0x0C),
            row_sel: Color32::from_rgb(0xD9, 0xE4, 0xFF),
            topbar: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            zebra: Color32::from_rgb(0xF7, 0xF8, 0xFA),
            sel_bg: Color32::from_rgb(0xB8, 0xCD, 0xFF),
            faint: Color32::from_rgb(0xF0, 0xF2, 0xF6),
            window: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        }
    }
}

thread_local! {
    static PALETTE: std::cell::Cell<Palette> = const { std::cell::Cell::new(Palette::dark()) };
}

fn pal() -> Palette {
    PALETTE.with(|p| p.get())
}

fn set_palette(p: Palette) {
    PALETTE.with(|c| c.set(p));
}

// ---------------------------------------------------------------- status
enum Status {
    Idle,
    Running {
        cancel: Arc<AtomicBool>,
        ticks: Arc<AtomicUsize>,
        total: usize,
        started: Instant,
        rx: Receiver<SearchResult>,
    },
}

impl Status {
    fn running(&self) -> bool {
        matches!(self, Status::Running { .. })
    }
}

struct App {
    pearl_y: String,
    pearl_v: String,
    dest_y: String,
    err_v: String,
    target_cnt: String,
    start_tick: String,
    end_tick: String,
    min_xz: String,
    max_xz: String,
    max_y: String,
    max_count: String,
    min_k: String,
    max_k: String,
    out_n: String,
    threads: String,

    version: McVersion,
    /// 允许 0.5 像素偏移（锁链那档），候选量约 ×4
    allow_chain: bool,
    /// 搜索算法：0 = v1.1.0，1 = v1.2.0，2 = v1.2.0α（两段式，快一倍）
    algo: u8,
    /// α 算法的伙伴截断数 / 配对窗口 / 目标数上限（开发者模式可调，不落盘）
    alpha_keep: usize,
    alpha_span: usize,
    alpha_cap: usize,
    /// 单次上炸用 AVX2 批量模拟
    use_avx2: bool,
    /// 算法选择浮窗 / 开发者模式
    show_algo: bool,
    dev_mode: bool,
    /// 暴力验证：临时结果 + 后台句柄
    brute_results: Vec<core::Solution>,
    brute_tick: Option<i32>,
    brute_rx: Option<std::sync::mpsc::Receiver<core::SearchResult>>,
    /// 偏移方块筛选：None = 不限
    block_mode: BlockMode,
    /// 水平偏移多选（约束 x/z 的余数）
    block_h: Vec<i32>,
    /// Y 偏移多选（约束 y 的余数）
    block_v: Vec<i32>,
    /// 材料多选
    block_mats: Vec<&'static str>,
    double_mode: bool,
    same_y: bool,
    allow_neg: bool,

    results: Vec<Solution>,
    flat_y: f64,
    elapsed: f64,
    used: Option<Params>,
    selected: Option<usize>,

    status: Status,
    error: Option<String>,
    toast: Option<(String, Instant)>,
    /// 选中结果 + 它的「同侧飞行」估算
    flight: Option<(usize, core::SameSideFlight)>,
    /// 结果预览面板是否打开
    preview_open: bool,
    /// 当前要渲染的投影（按选中的结果现生成）
    preview_litematic: Option<std::path::PathBuf>,
    /// 本机 java.exe 路径（渲染用），空 = 还没探测到
    java_path: String,
    /// 四个角度各自的渲染结果
    preview_imgs: Vec<Option<egui::TextureHandle>>,
    preview_angle: usize,
    preview_err: String,
    /// 另存为对话框里正在编辑的路径（None = 不显示）
    save_dialog: Option<String>,
    /// 导入 TXT 的路径输入框
    import_dialog: Option<String>,
    /// 当前结果是否来自导入（而不是刚算出来的）
    imported: bool,
    /// 并发渲染通道与未完成数
    preview_rx: Option<std::sync::mpsc::Receiver<(usize, u32, Result<std::path::PathBuf, String>)>>,
    preview_pending: usize,
    /// 渲染代次：换结果时 +1，旧的渲染结果按代次丢弃
    preview_gen: u32,
    /// 主题偏好（跟随系统 / 亮色 / 暗色）
    theme_mode: ThemeMode,
    /// 已经应用到 egui 的主题（true=暗色），None 表示还没装过
    applied_dark: Option<bool>,
    /// 标题悬停计时（>1s 才弹出关于信息）
    title_hover: Option<Instant>,
    /// 表格排序：None = 按偏差（搜索默认序）
    sort_key: Option<SortKey>,
    sort_asc: bool,
    show_help: bool,
    ran_once: bool,
}

impl Default for App {
    fn default() -> Self {
        let threads = std::thread::available_parallelism()
            .map(|v| v.get())
            .unwrap_or(4)
            .to_string();
        Self {
            pearl_y: "94.98".into(),
            pearl_v: "1".into(),
            dest_y: "250".into(),
            err_v: "0".into(),
            target_cnt: "0".into(),
            start_tick: "3".into(),
            end_tick: "58".into(),
            min_xz: "21".into(),
            max_xz: "64".into(),
            max_y: "64".into(),
            max_count: "16".into(),
            min_k: "0".into(),
            max_k: "1".into(),
            out_n: "100".into(),
            threads,
            version: McVersion::V1212,
            block_mode: BlockMode::None,
            block_h: Vec::new(),
            block_v: Vec::new(),
            block_mats: Vec::new(),
            double_mode: false,
            same_y: true,
            allow_neg: false,
            results: Vec::new(),
            flat_y: f64::NAN,
            elapsed: 0.0,
            used: None,
            selected: None,
            status: Status::Idle,
            error: None,
            toast: None,
            flight: None,
            preview_open: false,
            preview_litematic: None,
            java_path: String::new(),
            preview_imgs: vec![None, None, None, None],
            preview_angle: 0,
            preview_err: String::new(),
            save_dialog: None,
            import_dialog: None,
            imported: false,
            allow_chain: false,
            algo: 2,
            alpha_keep: 3,
            alpha_span: 1,
            alpha_cap: 12,
            use_avx2: true,
            show_algo: false,
            dev_mode: false,
            brute_results: Vec::new(),
            brute_tick: None,
            brute_rx: None,
            preview_rx: None,
            preview_pending: 0,
            preview_gen: 0,
            theme_mode: ThemeMode::System,
            applied_dark: None,
            title_hover: None,
            sort_key: Some(SortKey::Dist),
            sort_asc: true,
            show_help: false,
            ran_once: false,
        }
    }
}

fn parse_f(s: &str, name: &str) -> Result<f64, String> {
    let t = s.trim();
    if t.is_empty() {
        return Err(format!("「{}」不能为空", name));
    }
    t.parse::<f64>()
        .map_err(|_| format!("「{}」不是有效数字：{}", name, t))
}

fn parse_i(s: &str, name: &str) -> Result<i32, String> {
    let t = s.trim();
    if t.is_empty() {
        return Err(format!("「{}」不能为空", name));
    }
    t.parse::<i32>()
        .map_err(|_| format!("「{}」不是有效整数：{}", name, t))
}

impl App {
    fn build_params(&self) -> Result<Params, String> {
        let mut max_count = parse_i(&self.max_count, "每组 TNT 最大数量")?;
        if max_count < 2 {
            return Err("每组 TNT 最大数量至少要 2".into());
        }
        if max_count % 2 != 0 {
            max_count -= 1;
        }
        let p = Params {
            version: self.version,
            pearl_y: parse_f(&self.pearl_y, "珍珠 Y 坐标")?,
            pearl_v: parse_f(&self.pearl_v, "珍珠 Y 动量")?,
            dest_tnt_y: parse_f(&self.dest_y, "目的地 TNT Y")?,
            error_value: parse_f(&self.err_v, "平射点误差值")?,
            target_tnt_count: parse_i(&self.target_cnt, "目的地 TNT 数量")?,
            start_tick: parse_i(&self.start_tick, "起始 tick")?,
            end_tick: parse_i(&self.end_tick, "结束 tick")?,
            min_xz: parse_i(&self.min_xz, "X/Z 最小偏移")?,
            max_xz: parse_i(&self.max_xz, "X/Z 最大偏移")?,
            den: if self.allow_chain { 2 } else { 1 },
            algo: self.algo,
            alpha_keep: self.alpha_keep,
            alpha_span: self.alpha_span,
            alpha_cap: self.alpha_cap,
            use_avx2: self.use_avx2,
            max_y: parse_i(&self.max_y, "Y 最大偏移")?,
            max_count,
            min_kinetic: parse_f(&self.min_k, "动能下限")?,
            max_kinetic: parse_f(&self.max_k, "动能上限")?,
            output_count: parse_i(&self.out_n, "输出条数")?.clamp(1, 20000) as usize,
            double_mode: self.double_mode,
            same_y: self.double_mode && self.same_y,
            allow_negative_y: self.allow_neg && !(self.double_mode && self.same_y),
            offset_mods: match self.block_mode {
                BlockMode::None => Vec::new(),
                BlockMode::Offset => self.block_h.clone(),
                BlockMode::Material => {
                    let mut all: Vec<i32> = Vec::new();
                    for (name, offs) in blocks::materials() {
                        if self.block_mats.contains(&name) {
                            for o in offs {
                                if !all.contains(&o) {
                                    all.push(o);
                                }
                            }
                        }
                    }
                    all
                }
            },
            y_mods: match self.block_mode {
                BlockMode::None => Vec::new(),
                BlockMode::Offset => self.block_v.clone(),
                BlockMode::Material => {
                    let mut all: Vec<i32> = Vec::new();
                    for (name, offs) in blocks::materials() {
                        if self.block_mats.contains(&name) {
                            for o in offs {
                                if !all.contains(&o) {
                                    all.push(o);
                                }
                            }
                        }
                    }
                    all
                }
            },
            threads: parse_i(&self.threads, "线程数")?.clamp(1, 64) as usize,
        };
        if p.start_tick > p.end_tick {
            return Err("起始 tick 不能大于结束 tick".into());
        }
        if p.min_xz > p.max_xz {
            return Err("X/Z 最小偏移不能大于最大偏移".into());
        }
        if p.min_kinetic > p.max_kinetic {
            return Err("动能下限不能大于上限".into());
        }
        Ok(p)
    }

    fn start(&mut self) {
        let params = match self.build_params() {
            Ok(p) => p,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        self.error = None;
        self.results.clear();
        self.selected = None;
        self.flight = None;
        self.sort_key = Some(SortKey::Dist);
        self.sort_asc = true;
        let total = (params.end_tick - params.start_tick + 1).max(1) as usize;
        let cancel = Arc::new(AtomicBool::new(false));
        let ticks = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = std::sync::mpsc::channel();
        let p = Arc::new(params);
        self.used = Some((*p).clone());
        let c2 = cancel.clone();
        let t2 = ticks.clone();
        let p2 = p.clone();
        std::thread::spawn(move || {
            let res = core::search(&p2, c2, t2);
            let _ = tx.send(res);
        });
        self.status = Status::Running {
            cancel,
            ticks,
            total,
            started: Instant::now(),
            rx,
        };
    }

    fn stop(&mut self) {
        if let Status::Running { cancel, .. } = &self.status {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// 根据「跟随系统 / 亮色 / 暗色」挑调色板；变了才重新装样式
    fn apply_theme(&mut self, ctx: &egui::Context) {
        let want_dark = match self.theme_mode {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => !matches!(ctx.system_theme(), Some(egui::Theme::Light)),
        };
        if self.applied_dark == Some(want_dark) {
            return;
        }
        self.applied_dark = Some(want_dark);
        set_palette(if want_dark {
            Palette::dark()
        } else {
            Palette::light()
        });
        ctx.set_theme(if want_dark {
            egui::ThemePreference::Dark
        } else {
            egui::ThemePreference::Light
        });
    }

    /// 只渲一个角度（小投影：JVM 启动是大头，按需渲最省）
    fn render_one(&mut self, idx: usize) {
        let java = self.java_path.trim().to_string();
        if java.is_empty() {
            self.preview_err = "没找到 Java，先在上面填 java.exe 路径".to_string();
            return;
        }
        let Some(path) = self.preview_litematic.clone() else {
            self.preview_err = "还没生成投影".to_string();
            return;
        };
        let litematic = path.display().to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        let (_, rot, slant) = renderer::ANGLES[idx];
        let gen = self.preview_gen;
        std::thread::spawn(move || {
            let dir = data_dir().join("preview").join(format!("{gen}_{idx}"));
            let r = renderer::render(&java, &litematic, rot, slant, &dir);
            let _ = tx.send((idx, gen, r));
        });
        self.preview_rx = Some(rx);
        self.preview_pending = 1;
    }

    /// 四个角度并发渲染（每个角度一个 java 进程）
    fn start_render(&mut self) {
        if self.preview_pending > 0 {
            return;
        }
        self.preview_err.clear();
        let java = self.java_path.trim().to_string();
        if java.is_empty() {
            self.preview_err = "没找到 Java，先在上面填 java.exe 路径".to_string();
            return;
        }
        let Some(path) = self.preview_litematic.clone() else {
            self.preview_err = "还没生成投影".to_string();
            return;
        };
        let litematic = path.display().to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        let gen = self.preview_gen;
        for (i, (_, rot, slant)) in renderer::ANGLES.iter().enumerate() {
            let tx = tx.clone();
            let java = java.clone();
            let litematic = litematic.clone();
            let rot = *rot;
            let slant = *slant;
            std::thread::spawn(move || {
                let dir = data_dir().join("preview").join(format!("{gen}_{i}"));
                let r = renderer::render(&java, &litematic, rot, slant, &dir);
                let _ = tx.send((i, gen, r));
            });
        }
        drop(tx);
        self.preview_rx = Some(rx);
        self.preview_pending = 4;
    }

    /// 收渲染结果
    fn poll_render(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.preview_rx else { return };
        let mut got: Vec<(usize, u32, Result<std::path::PathBuf, String>)> = Vec::new();
        while let Ok(item) = rx.try_recv() {
            got.push(item);
        }
        for (i, gen, res) in got {
            if gen != self.preview_gen {
                continue; // 换成别的结果了，这次渲染作废
            }
            self.preview_pending = self.preview_pending.saturating_sub(1);
            match res {
                Ok(png) => match std::fs::read(&png) {
                    Ok(bytes) => match image::load_from_memory(&bytes) {
                        Ok(img) => {
                            let rgba = img.to_rgba8();
                            let size = [rgba.width() as usize, rgba.height() as usize];
                            let pixels = rgba
                                .pixels()
                                .map(|p| Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
                                .collect();
                            let ci = egui::ColorImage { size, pixels };
                            self.preview_imgs[i] = Some(ctx.load_texture(
                                format!("preview_{i}"),
                                ci,
                                Default::default(),
                            ));
                        }
                        Err(_) => self.preview_err = "PNG 解码失败".to_string(),
                    },
                    Err(e) => self.preview_err = format!("读图失败：{e}"),
                },
                Err(e) => self.preview_err = e,
            }
        }
        if self.preview_pending == 0 {
            self.preview_rx = None;
        }
        ctx.request_repaint();
    }

    fn poll_brute(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.brute_rx else { return };
        match rx.try_recv() {
            Ok(res) => {
                self.brute_results = res.solutions;
                self.brute_rx = None;
                self.toast(format!("暴力验证完成：{} 条", self.brute_results.len()));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.brute_rx = None;
            }
        }
    }

    /// 对当前选中那条结果的 tick 做一次全枚举（慢，几十秒），结果只作临时对照
    fn run_brute(&mut self, tick: i32) {
        let mut p = match self.build_params() {
            Ok(p) => p,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        p.algo = 3;
        p.start_tick = tick;
        p.end_tick = tick;
        p.output_count = 10;
        p.threads = 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let ticks = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let res = core::search(&p, cancel, ticks);
            let _ = tx.send(res);
        });
        self.brute_rx = Some(rx);
        self.brute_tick = Some(tick);
        self.brute_results.clear();
        self.toast(format!("正在暴力验证 tick {tick}，可能要几十秒"));
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let mut finished: Option<(SearchResult, f64)> = None;
        if let Status::Running { rx, started, .. } = &self.status {
            if let Ok(res) = rx.try_recv() {
                finished = Some((res, started.elapsed().as_secs_f64()));
            }
        }
        if let Some((res, secs)) = finished {
            self.ran_once = true;
            self.elapsed = secs;
            self.flat_y = res.flat_y;
            self.results = res.solutions;
            if !self.results.is_empty() {
                self.selected = Some(0);
            }
            self.status = Status::Idle;
            ctx.request_repaint();
        }
    }

    fn progress(&self) -> (usize, usize) {
        match &self.status {
            Status::Running { ticks, total, .. } => (ticks.load(Ordering::Relaxed), *total),
            _ => (0, 0),
        }
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn import_txt(&mut self, path: &str) {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                self.toast(format!("读取失败：{e}"));
                return;
            }
        };
        let (sols, marked) = core::parse_dump(&text);
        if sols.is_empty() {
            self.toast("没解析出任何结果（格式不匹配？）");
            return;
        }
        self.results = sols;
        self.selected = None;
        self.flight = None;
        self.sort_key = Some(SortKey::Dist);
        self.sort_asc = true;
        self.imported = true;
        let ver = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("程序版本:"))
            .map(|v| v.trim().to_string());
        let n = self.results.len();
        if marked {
            match ver {
                Some(v) => self.toast(format!("已导入 {n} 条（{v} 导出）")),
                None => self.toast(format!("已导入 {n} 条（本程序导出）")),
            }
        } else {
            self.toast(format!("已导入 {n} 条（未识别到结尾标记，可能是别家格式）"));
        }
    }

    fn export_txt(&mut self) {
        if self.results.is_empty() {
            self.toast("没有结果可导出");
            return;
        }
        let mut text = String::new();
        if let Some(p) = &self.used {
            text.push_str(&core::describe_params(p, self.flat_y));
        }
        text.push_str(&format!("程序版本: {APP_VERSION}
"));
        let den = self.results.first().map(|s| s.den).unwrap_or(1);
        text.push_str(&format!("偏移分母: {den}
"));
        text.push_str("---
");
        for (i, s) in self.results.iter().enumerate() {
            text.push_str(&core::solution_text(i, s));
        }
        text.push_str(core::DUMP_MARK);
        text.push('\n');
        let dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::env::temp_dir());
        let path = dir.join("pearl_tnt_results.txt");
        match std::fs::write(&path, text) {
            Ok(_) => {
                let msg = format!("已导出 {}", path.display());
                self.toast(msg);
            }
            Err(e) => {
                let msg = format!("写入失败：{}", e);
                self.toast(msg);
            }
        }
    }

    fn all_text(&self) -> String {
        let mut text = String::new();
        if let Some(p) = &self.used {
            text.push_str(&core::describe_params(p, self.flat_y));
        }
        for (i, s) in self.results.iter().enumerate() {
            text.push_str(&core::solution_text(i, s));
        }
        text
    }
}

// ---------------------------------------------------------------- widgets
fn card<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let frame = egui::Frame {
        fill: pal().card,
        stroke: Stroke::new(1.0_f32, pal().card_border),
        rounding: Rounding::same(12.0),
        inner_margin: egui::Margin::same(14.0),
        ..Default::default()
    };
    let inner = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !title.is_empty() {
            ui.label(RichText::new(title).size(13.0).color(pal().text).strong());
            ui.add_space(9.0);
        }
        add(ui)
    });
    ui.add_space(10.0);
    inner.inner
}

fn field(ui: &mut egui::Ui, label: &str, buf: &mut String, hint: &str) {
    ui.label(RichText::new(label).size(11.5).color(pal().muted));
    ui.add_space(3.0);
    let w = ui.available_width();
    ui.add(
        egui::TextEdit::singleline(buf)
            .desired_width(w)
            .font(egui::TextStyle::Monospace)
            .hint_text(RichText::new(hint).color(pal().dim)),
    );
    ui.add_space(7.0);
}

fn row2(ui: &mut egui::Ui, a: (&str, &mut String, &str), b: (&str, &mut String, &str)) {
    let (l1, b1, h1) = a;
    let (l2, b2, h2) = b;
    ui.columns(2, |cols| {
        field(&mut cols[0], l1, b1, h1);
        field(&mut cols[1], l2, b2, h2);
    });
}

fn check(ui: &mut egui::Ui, on: &mut bool, text: &str, enabled: bool) {
    let mut v = *on;
    let resp = ui.add_enabled(enabled, egui::Checkbox::new(&mut v, text));
    if resp.changed() {
        *on = v;
    }
}

/// 偏移勾选列表：标题 + 全选/清空 + 每行「勾选框 / 偏移值 / 对应方块」
fn offset_check_list(ui: &mut egui::Ui, title: &str, rows: &[(i32, String)], sel: &mut Vec<i32>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(11.5).color(pal().text).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let all = rows.iter().all(|(o, _)| sel.contains(o));
            if ui
                .button(RichText::new(if all { "清空" } else { "全选" }).size(10.5))
                .clicked()
            {
                if all {
                    sel.clear();
                } else {
                    *sel = rows.iter().map(|(o, _)| *o).collect();
                }
            }
        });
    });
    ui.add_space(4.0);
    for (off, text) in rows {
        let mut on = sel.contains(off);
        ui.horizontal(|ui| {
            if ui.checkbox(&mut on, "").changed() {
                if on {
                    sel.push(*off);
                } else {
                    sel.retain(|o| o != off);
                }
            }
            ui.label(
                RichText::new(format!("{off}"))
                    .size(11.0)
                    .color(if on { pal().text } else { pal().muted })
                    .font(FontId::new(11.0, FontFamily::Monospace)),
            );
            ui.add_space(4.0);
            ui.label(RichText::new(text).size(10.5).color(pal().dim));
        });
    }
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(10.5).color(pal().dim));
}

// ---------------------------------------------------------------- table
#[derive(Clone, Copy, PartialEq, Eq)]
enum ThemeMode {
    System,
    Light,
    Dark,
}

impl ThemeMode {
    fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "跟随系统",
            ThemeMode::Light => "亮色",
            ThemeMode::Dark => "暗色",
        }
    }

}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockMode {
    None,
    Offset,
    Material,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortKey {
    BlastTick,
    FlightTick,
    Dist,
}

struct Col {
    title: &'static str,
    width: f32,
    mono: bool,
    right: bool,
    sort: Option<SortKey>,
}

const COL_HEAD_H: f32 = 26.0;

fn draw_table(
    ui: &mut egui::Ui,
    cols: &[Col],
    rows: &[(usize, Solution)],
    selected: &mut Option<usize>,
    sort: &mut (Option<SortKey>, bool),
) {
    let row_h = 26.0;
    let total_w: f32 = cols.iter().map(|c| c.width).sum();
    let width = total_w.max(ui.available_width());

    // header
    let (hrect, _) =
        ui.allocate_exact_size(egui::vec2(width, COL_HEAD_H), egui::Sense::hover());
    let mut x = hrect.left() + 10.0;
    for c in cols {
        let r = egui::Rect::from_min_size(
            egui::pos2(x, hrect.top()),
            egui::vec2(c.width - 10.0, hrect.height()),
        );
        let active = c.sort.is_some() && sort.0 == c.sort;
        if c.sort.is_some() {
            let resp = ui.interact(r, ui.id().with(("sort", c.title)), egui::Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                if active {
                    sort.1 = !sort.1;
                } else {
                    sort.0 = c.sort;
                    sort.1 = true;
                }
            }
        }
        let mut label = c.title.to_string();
        if let Some(k) = c.sort {
            if sort.0 == Some(k) {
                label.push_str(if sort.1 { " ▲" } else { " ▼" });
            }
        }
        ui.painter().text(
            if c.right { r.right_center() } else { r.left_center() },
            if c.right { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER },
            label,
            FontId::new(11.0, FontFamily::Proportional),
            if active { pal().accent } else { pal().muted },
        );
        x += c.width;
    }
    ui.painter().hline(
        hrect.x_range(),
        hrect.bottom(),
        Stroke::new(1.0_f32, pal().card_border),
    );

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt("result_table")
        .show(ui, |ui| {
            for (i, (orig, s)) in rows.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(width, row_h),
                    egui::Sense::click(),
                );
                let is_sel = *selected == Some(*orig);
                if is_sel {
                    ui.painter().rect_filled(rect, Rounding::ZERO, pal().row_sel);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, Rounding::ZERO, pal().hover);
                } else if i % 2 == 1 {
                    ui.painter().rect_filled(
                        rect,
                        Rounding::ZERO,
                        pal().zebra,
                    );
                }
                let cells: Vec<String> = vec![
                    format!("{}", i + 1),
                    format!("{}", s.blast_tick),
                    s.label1(),
                    s.label2(),
                    format!("{:.6}", s.total_delta),
                    format!("{}", s.best_after_tick),
                    format!("{:.1e}", s.dist),
                ];
                let mut x = rect.left() + 10.0;
                for (ci, c) in cols.iter().enumerate() {
                    let r = egui::Rect::from_min_size(
                        egui::pos2(x, rect.top()),
                        egui::vec2(c.width - 10.0, rect.height()),
                    );
                    let color = if ci == 6 {
                        if s.dist < 0.0005 {
                            pal().ok
                        } else if s.dist < 0.01 {
                            pal().text
                        } else {
                            pal().muted
                        }
                    } else if ci == 0 {
                        pal().dim
                    } else {
                        pal().text
                    };
                    let txt = cells.get(ci).cloned().unwrap_or_default();
                    ui.painter().text(
                        if c.right { r.right_center() } else { r.left_center() },
                        if c.right {
                            egui::Align2::RIGHT_CENTER
                        } else {
                            egui::Align2::LEFT_CENTER
                        },
                        txt,
                        if c.mono {
                            FontId::new(12.0, FontFamily::Monospace)
                        } else {
                            FontId::new(12.0, FontFamily::Proportional)
                        },
                        color,
                    );
                    x += c.width;
                }
                if resp.clicked() {
                    *selected = Some(*orig);
                }
            }
            ui.add_space(6.0);
        });
}

// ---------------------------------------------------------------- app
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.apply_theme(ctx);
        self.poll_render(ctx);
        self.poll(ctx);

        if self.status.running() {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }

        // -------- 预览侧栏
        if self.preview_open && !LITE {
            egui::SidePanel::right("preview_panel")
                .exact_width(420.0)
                .resizable(false)
                .frame(
                    egui::Frame::none()
                        .fill(pal().bg)
                        .inner_margin(egui::Margin::same(10.0)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("布局预览")
                                .size(13.0)
                                .color(pal().text)
                                .strong(),
                        );
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui.button(RichText::new("关闭").size(11.5)).clicked() {
                                    self.preview_open = false;
                                }
                            },
                        );
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let ok = !self.java_path.is_empty();
                        ui.label(
                            RichText::new(if ok { "Java" } else { "未找到 Java" })
                                .size(11.0)
                                .color(if ok { pal().muted } else { pal().warn }),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.java_path)
                                .desired_width(ui.available_width() - 56.0)
                                .hint_text("java.exe 路径（可手动填）"),
                        );
                        if ui.button(RichText::new("保存").size(11.0)).clicked() && !self.java_path.is_empty() {
                            java::save(&self.java_path);
                            self.toast("已保存 java 路径");
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for (i, (name, _, _)) in renderer::ANGLES.iter().enumerate() {
                            let sel = self.preview_angle == i;
                            let text = RichText::new(*name)
                                .size(11.0)
                                .color(if sel { pal().bg } else { pal().text });
                            if ui
                                .add(
                                    egui::Button::new(text)
                                        .fill(if sel { pal().text } else { pal().input_bg })
                                        .rounding(Rounding::same(7.0)),
                                )
                                .clicked()
                            {
                                self.preview_angle = i;
                                if self.preview_imgs[i].is_none() && self.preview_pending == 0 {
                                    self.render_one(i);
                                }
                            }
                        }
                    });
                    if self.preview_pending == 0 && self.preview_imgs.iter().all(|x| x.is_none()) {
                        if ui.add(egui::Button::new(RichText::new("渲染").size(11.5))).clicked() {
                            self.start_render();
                        }
                    }
                    if self.preview_pending > 0 {
                        let done = 4 - self.preview_pending;
                        ui.add_space(4.0);
                        ui.add(egui::ProgressBar::new(done as f32 / 4.0).text(
                            RichText::new(format!("渲染中 {done}/4（并发跑，约 2-4 秒）")).size(11.0),
                        ));
                    }
                    if !self.preview_err.is_empty() {
                        ui.add_space(4.0);
                        ui.label(RichText::new(&self.preview_err).size(11.0).color(pal().warn));
                    }
                    if self.preview_litematic.is_some()
                        && ui
                            .add(egui::Button::new(RichText::new("投影另存为…").size(11.5)))
                            .on_hover_text("把当前这行的投影另存到别处")
                            .clicked()
                    {
                        self.save_dialog = Some(default_save_path());
                    }
                    ui.add_space(6.0);
                    if let Some(img) = self.preview_imgs.get(self.preview_angle).and_then(|x| x.clone()) {
                        let w = ui.available_width();
                        ui.add(egui::Image::new(&img).fit_to_exact_size(egui::vec2(w, w)));
                    } else {
                        hint(ui, "选角度后点「渲染」，四个角度并发出图");
                    }
                });
        }

        // -------- top bar
        egui::TopBottomPanel::top("topbar")
            .exact_height(58.0)
            .frame(
                egui::Frame::none()
                    .fill(pal().topbar)
                    .inner_margin(egui::Margin::symmetric(18.0, 10.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let title_resp = ui
                        .label(RichText::new(APP_NAME).size(16.0).color(pal().text).strong())
                        .on_hover_cursor(egui::CursorIcon::Default);
                    if title_resp.hovered() {
                        let since = *self.title_hover.get_or_insert_with(Instant::now);
                        if since.elapsed().as_secs_f32() >= 1.0 {
                            egui::Area::new(egui::Id::new("title_about"))
                                .fixed_pos(
                                    title_resp.rect.left_bottom() + egui::vec2(0.0, 6.0),
                                )
                                .order(egui::Order::Foreground)
                                .interactable(false)
                                .show(ui.ctx(), |ui| {
                                    egui::Frame {
                                        fill: pal().card,
                                        stroke: Stroke::new(1.0_f32, pal().card_border),
                                        rounding: Rounding::same(8.0),
                                        inner_margin: egui::Margin::symmetric(9.0, 6.0),
                                        ..Default::default()
                                    }
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(APP_VERSION).size(11.5).color(pal().text),
                                        );
                                        ui.label(
                                            RichText::new("作者：Sylph_XiErF")
                                                .size(10.5)
                                                .color(pal().muted),
                                        );
                                    });
                                });
                        }
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(80));
                    } else {
                        self.title_hover = None;
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("TNT 布局搜索")
                            .size(11.0)
                            .color(pal().muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("使用说明").clicked() {
                            self.show_help = !self.show_help;
                        }
                        ui.add_space(10.0);
                        egui::ComboBox::from_id_salt("theme")
                            .selected_text(self.theme_mode.label())
                            .width(96.0)
                            .show_ui(ui, |ui| {
                                for m in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark] {
                                    let _ = ui.selectable_value(
                                        &mut self.theme_mode,
                                        m,
                                        m.label(),
                                    );
                                }
                            });
                        ui.add_space(4.0);
                        ui.label(RichText::new("主题").size(11.0).color(pal().muted));
                        ui.add_space(14.0);
                        egui::ComboBox::from_id_salt("ver")
                            .selected_text(self.version.label())
                            .width(150.0)
                            .show_ui(ui, |ui| {
                                for v in McVersion::all() {
                                    ui.selectable_value(&mut self.version, v, v.label());
                                }
                            });
                        ui.add_space(6.0);
                        ui.label(RichText::new("版本").size(11.0).color(pal().muted));
                        ui.add_space(14.0);

                        // mode switch
                        if ui
                            .add(egui::Button::new(
                                RichText::new("双次上炸")
                                    .size(12.0)
                                    .color(if self.double_mode { pal().bg } else { pal().muted }),
                            )
                            .fill(if self.double_mode { pal().text } else { pal().input_bg })
                            .stroke(Stroke::new(1.0_f32, if self.double_mode { pal().text } else { pal().input_border }))
                            .rounding(Rounding::same(8.0)))
                            .clicked()
                        {
                            self.double_mode = true;
                            self.flight = None;
                        }
                        ui.add_space(4.0);
                        if ui
                            .add(egui::Button::new(
                                RichText::new("单次上炸")
                                    .size(12.0)
                                    .color(if !self.double_mode { pal().bg } else { pal().muted }),
                            )
                            .fill(if !self.double_mode { pal().text } else { pal().input_bg })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if !self.double_mode { pal().text } else { pal().input_border },
                            ))
                            .rounding(Rounding::same(8.0)))
                            .clicked()
                        {
                            self.double_mode = false;
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new("模式").size(11.0).color(pal().muted));
                    });
                });
                let r = ui.max_rect();
                ui.painter().hline(
                    egui::Rangef::new(r.left() - 18.0, r.right() + 18.0),
                    r.bottom() + 10.0,
                    Stroke::new(1.0_f32, pal().card_border),
                );
            });

        // -------- footer: credits
        egui::TopBottomPanel::bottom("footer")
            .exact_height(30.0)
            .frame(
                egui::Frame::none()
                    .fill(pal().topbar)
                    .inner_margin(egui::Margin {
                        left: 18.0,
                        right: 18.0,
                        top: 0.0,
                        bottom: 0.0,
                    }),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new("鸣谢").size(10.5).color(pal().dim));
                    ui.add_space(8.0);
                    ui.label(RichText::new(CREDITS).size(11.0).color(pal().muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("物理口径参照 Minecraft 1.21.2 服务端源码")
                                .size(10.0)
                                .color(pal().dim),
                        );
                    });
                });
                let r = ui.max_rect();
                ui.painter().hline(
                    egui::Rangef::new(r.left() - 18.0, r.right() + 18.0),
                    r.top() - 1.0,
                    Stroke::new(1.0_f32, pal().card_border),
                );
            });

        // -------- left parameter panel
        egui::SidePanel::left("params")
            .exact_width(432.0)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(pal().bg)
                    .inner_margin(egui::Margin::symmetric(14.0, 12.0)),
            )
            .show(ctx, |ui| {
                egui::TopBottomPanel::bottom("param_bar")
                    .exact_height(112.0)
                    .frame(
                        egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin {
                            left: 0.0,
                            right: 0.0,
                            top: 10.0,
                            bottom: 0.0,
                        }),
                    )
                    .show_inside(ui, |ui| {
                        let (done, total) = self.progress();
                        if let Status::Running { .. } = &self.status {
                            let frac = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                            ui.add(
                                egui::ProgressBar::new(frac)
                                    .desired_width(ui.available_width())
                                    .fill(pal().accent)
                                    .text(
                                        RichText::new(format!("{}/{} tick", done, total))
                                            .size(11.0)
                                            .color(pal().text),
                                    ),
                            );
                        } else {
                            let txt = if self.error.is_some() {
                                "参数有误".to_string()
                            } else if self.results.is_empty() {
                                "就绪".to_string()
                            } else {
                                format!("完成 · {:.2}s · {} 条", self.elapsed, self.results.len())
                            };
                            ui.label(
                                RichText::new(txt)
                                    .size(11.0)
                                    .color(if self.error.is_some() { pal().warn } else { pal().muted }),
                            );
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let running = self.status.running();
                            let bw = (ui.available_width() - 10.0) * 0.66;
                            if ui
                                .add_enabled(
                                    !running,
                                    egui::Button::new(
                                        RichText::new("开始计算")
                                            .size(13.0)
                                            .color(pal().bg)
                                            .strong(),
                                    )
                                    .fill(if running { pal().dim } else { pal().text })
                                    .rounding(Rounding::same(9.0))
                                    .min_size(egui::vec2(bw, 34.0)),
                                )
                                .clicked()
                            {
                                self.start();
                            }
                            if ui
                                .add_enabled(
                                    running,
                                    egui::Button::new(RichText::new("停止").size(13.0).color(pal().text))
                                        .fill(pal().input_bg)
                                        .stroke(Stroke::new(1.0_f32, pal().input_border))
                                        .rounding(Rounding::same(9.0))
                                        .min_size(egui::vec2(ui.available_width(), 34.0)),
                                )
                                .clicked()
                            {
                                self.stop();
                            }
                        });
                        if let Some(err) = self.error.clone() {
                            ui.add_space(6.0);
                            ui.label(RichText::new(err).size(11.0).color(pal().warn));
                        }
                    });

                // 算法选择入口（浮窗在 update 顶层绘制）
                let algo_name = match self.algo {
                    0 => "v1.1.0",
                    1 => "v1.2.0",
                    2 => "v1.2.0α",
                    _ => "暴力全枚举",
                };
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(format!("算法：{algo_name}   ▾"))
                                .size(12.0)
                                .color(pal().text),
                        )
                        .fill(pal().input_bg)
                        .stroke(Stroke::new(1.0_f32, pal().input_border))
                        .rounding(Rounding::same(9.0))
                        .min_size(egui::vec2(ui.available_width(), 30.0)),
                    )
                    .on_hover_text("点开选择搜索算法；默认 v1.2.0α")
                    .clicked()
                {
                    self.show_algo = true;
                }
                ui.add_space(6.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .id_salt("param_scroll")
                    .show(ui, |ui| {
                        card(ui, "珍珠", |ui| {
                            row2(
                                ui,
                                ("珍珠 Y 坐标", &mut self.pearl_y, "94.98"),
                                ("珍珠 Y 动量", &mut self.pearl_v, "1"),
                            );
                            hint(ui, "珍珠进入计算时的坐标与动量（爆炸前的运动起点）");
                        });

                        card(ui, "目标", |ui| {
                            row2(
                                ui,
                                ("目的地 TNT Y", &mut self.dest_y, "250"),
                                ("平射点误差值（可正负）", &mut self.err_v, "0"),
                            );
                            field(ui, "目的地 TNT 数量", &mut self.target_cnt, "0");
                            hint(ui, "目的地 TNT Y：最后空爆那颗 TNT 的底部中心 Y（log tnt 读）");
                        });

                        card(ui, "穷举范围", |ui| {
                            row2(
                                ui,
                                ("起始 tick", &mut self.start_tick, "3"),
                                ("结束 tick", &mut self.end_tick, "58"),
                            );
                            row2(
                                ui,
                                ("X/Z 最小偏移像素", &mut self.min_xz, "21"),
                                ("X/Z 最大偏移像素", &mut self.max_xz, "64"),
                            );
                            row2(
                                ui,
                                ("Y 最大偏移像素（向下）", &mut self.max_y, "64"),
                                ("每组 TNT 最大数量", &mut self.max_count, "16"),
                            );
                            row2(
                                ui,
                                ("动能下限", &mut self.min_k, "0"),
                                ("动能上限", &mut self.max_k, "1"),
                            );
                            row2(
                                ui,
                                ("输出条数", &mut self.out_n, "100"),
                                ("CPU 线程数", &mut self.threads, "自动"),
                            );
                        });

                        card(ui, "偏移方块（可选）", |ui| {
                            ui.horizontal(|ui| {
                                for (mode, label) in [
                                    (BlockMode::None, "不限"),
                                    (BlockMode::Offset, "按偏移"),
                                    (BlockMode::Material, "按材料"),
                                ] {
                                    let sel = self.block_mode == mode;
                                    let text = RichText::new(label)
                                        .size(11.5)
                                        .color(if sel { pal().bg } else { pal().muted });
                                    if ui
                                        .add(
                                            egui::Button::new(text)
                                                .fill(if sel { pal().text } else { pal().input_bg })
                                                .stroke(Stroke::new(
                                                    1.0_f32,
                                                    if sel { pal().text } else { pal().input_border },
                                                ))
                                                .rounding(Rounding::same(7.0))
                                                .min_size(egui::vec2(62.0, 24.0)),
                                        )
                                        .clicked()
                                    {
                                        self.block_mode = mode;
                                        self.block_h.clear();
                                        self.block_v.clear();
                                        self.block_mats.clear();
                                    }
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.checkbox(
                                            &mut self.allow_chain,
                                            RichText::new("允许锁链").size(11.5),
                                        )
                                        .on_hover_text(
                                            "勾选后偏移可以取 6.5px 这类半像素（锁链碰撞 9.5）。候选量约 ×4，搜索会慢一些。",
                                        );
                                    },
                                );
                            });
                            ui.add_space(8.0);
                            match self.block_mode {
                                BlockMode::None => {
                                    hint(
                                        ui,
                                        "限制 TNT 的 x/z（或 y）偏移余数必须等于「16 − 方块碰撞」。不限制＝只按 -1/-2/-6 规则排除。",
                                    );
                                }
                                BlockMode::Offset => {
                                    let h_rows = blocks::offset_rows(true);
                                    let v_rows = blocks::offset_rows(false);
                                    let w = ui.available_width();
                                    ui.allocate_ui(egui::vec2(w, 230.0), |ui| {
                                        egui::ScrollArea::vertical()
                                            .auto_shrink([false, false])
                                            .id_salt("offset_rows")
                                            .show(ui, |ui| {
                                                offset_check_list(
                                                    ui,
                                                    "水平偏移（约束 x / z）",
                                                    &h_rows,
                                                    &mut self.block_h,
                                                );
                                                ui.add_space(10.0);
                                                ui.separator();
                                                ui.add_space(6.0);
                                                offset_check_list(
                                                    ui,
                                                    "Y 偏移（竖直方向）",
                                                    &v_rows,
                                                    &mut self.block_v,
                                                );
                                            });
                                    });
                                }
                                BlockMode::Material => {
                                    let mats = blocks::materials();
                                    let all_selected = !mats.is_empty()
                                        && mats.iter().all(|(n, _)| self.block_mats.contains(n));
                                    if ui
                                        .button(
                                            RichText::new(if all_selected { "清空" } else { "全选" })
                                                .size(11.0),
                                        )
                                        .clicked()
                                    {
                                        if all_selected {
                                            self.block_mats.clear();
                                        } else {
                                            self.block_mats =
                                                mats.iter().map(|(n, _)| *n).collect();
                                        }
                                    }
                                    ui.add_space(4.0);
                                    let w = ui.available_width();
                                    ui.allocate_ui(egui::vec2(w, 240.0), |ui| {
                                        egui::ScrollArea::vertical()
                                            .auto_shrink([false, false])
                                            .id_salt("material_list")
                                            .show(ui, |ui| {
                                                for (name, offs) in mats.iter() {
                                                    let mut on = self.block_mats.contains(name);
                                                    ui.horizontal(|ui| {
                                                        if ui.checkbox(&mut on, "").changed() {
                                                            if on {
                                                                self.block_mats.push(*name);
                                                            } else {
                                                                self.block_mats.retain(|n| n != name);
                                                            }
                                                        }
                                                        ui.label(
                                                            RichText::new(*name)
                                                                .size(11.5)
                                                                .color(pal().text),
                                                        );
                                                        ui.add_space(6.0);
                                                        let txt = offs
                                                            .iter()
                                                            .map(|o| o.to_string())
                                                            .collect::<Vec<_>>()
                                                            .join("·");
                                                        ui.label(
                                                            RichText::new(format!("偏移 {txt}"))
                                                                .size(10.5)
                                                                .color(pal().dim),
                                                        );
                                                    });
                                                }
                                            });
                                    });
                                }
                            }
                        });

                        card(ui, "选项", |ui| {
                            check(
                                ui,
                                &mut self.same_y,
                                "两组 TNT 全部同高（仅双次上炸）",
                                self.double_mode,
                            );
                            ui.add_space(4.0);
                            check(
                                ui,
                                &mut self.allow_neg,
                                "允许负 Y 动量 TNT（TNT 摆在珍珠上方，需未勾选同高）",
                                !(self.double_mode && self.same_y),
                            );
                        });
                    });
            });

        self.poll_brute(ctx);

        // -------- central: results
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(pal().bg)
                    .inner_margin(egui::Margin::symmetric(16.0, 12.0)),
            )
            .show(ctx, |ui| {
                // -------- 暴力验证的临时结果（不参与主表、可清除）
                if self.brute_rx.is_some() || !self.brute_results.is_empty() {
                    egui::Frame::none()
                        .fill(pal().input_bg)
                        .rounding(Rounding::same(8.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let head = match self.brute_tick {
                                    Some(t) if self.brute_rx.is_some() => format!("暴力验证 tick {t} · 进行中…"),
                                    Some(t) => format!("暴力验证 tick {t} · {} 条（临时）", self.brute_results.len()),
                                    None => "暴力验证（临时）".to_string(),
                                };
                                ui.label(RichText::new(head).size(12.0).color(pal().warn).strong());
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button(RichText::new("清除").size(11.0)).clicked() {
                                        self.brute_results.clear();
                                        self.brute_tick = None;
                                        self.brute_rx = None;
                                    }
                                });
                            });
                            for (i, b) in self.brute_results.iter().take(5).enumerate() {
                                let g1 = b.label1();
                                let g2 = b.label2();
                                ui.label(
                                    RichText::new(format!(
                                        "#{}  t={}  {} ||| {}  偏差 {:.1e}",
                                        i + 1, b.blast_tick, g1, g2, b.dist
                                    ))
                                    .size(11.0)
                                    .color(pal().text),
                                );
                            }
                        });
                    ui.add_space(6.0);
                }
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("结果  {}", self.results.len()))
                            .size(14.0)
                            .color(pal().text)
                            .strong(),
                    );
                    if !self.results.is_empty() {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(format!(
                                "平射点珍珠 Y = {:.6}",
                                self.flat_y
                            ))
                            .size(11.0)
                            .color(pal().muted),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                !self.results.is_empty(),
                                egui::Button::new(
                                    RichText::new("导出 TXT").size(12.0).color(pal().text),
                                )
                                .fill(pal().input_bg)
                                .stroke(Stroke::new(1.0_f32, pal().input_border))
                                .rounding(Rounding::same(8.0)),
                            )
                            .clicked()
                        {
                            self.export_txt();
                        }
                        ui.add_space(6.0);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("导入 TXT").size(12.0).color(pal().text),
                                )
                                .fill(pal().input_bg)
                                .stroke(Stroke::new(1.0_f32, pal().input_border))
                                .rounding(Rounding::same(8.0)),
                            )
                            .on_hover_text("读回本程序导出的结果文件，直接填进表里，不重新计算")
                            .clicked()
                        {
                            let dir = std::env::current_exe()
                                .ok()
                                .and_then(|p| p.parent().map(|p| p.to_path_buf()))
                                .unwrap_or_else(|| std::env::temp_dir());
                            self.import_dialog =
                                Some(dir.join("pearl_tnt_results.txt").display().to_string());
                        }
                        ui.add_space(6.0);
                        if ui
                            .add_enabled(
                                !self.results.is_empty(),
                                egui::Button::new(
                                    RichText::new("复制全部").size(12.0).color(pal().text),
                                )
                                .fill(pal().input_bg)
                                .stroke(Stroke::new(1.0_f32, pal().input_border))
                                .rounding(Rounding::same(8.0)),
                            )
                            .clicked()
                        {
                            let t = self.all_text();
                            ctx.copy_text(t);
                            self.toast("已复制到剪贴板");
                        }
                    });
                });
                ui.add_space(8.0);

                if let Some((msg, at)) = self.toast.clone() {
                    if at.elapsed().as_secs_f32() < 4.0 {
                        ui.label(RichText::new(msg).size(11.0).color(pal().ok));
                        ctx.request_repaint_after(std::time::Duration::from_millis(200));
                    } else {
                        self.toast = None;
                    }
                }

                let mut rows: Vec<(usize, Solution)> =
                    self.results.iter().cloned().enumerate().collect();
                let cols = vec![
                    Col { title: "#", width: 42.0, mono: true, right: false, sort: None },
                    Col { title: "tick", width: 58.0, mono: true, right: false, sort: Some(SortKey::BlastTick) },
                    Col { title: "第一组 TNT（Y 相对珍珠整数）", width: 196.0, mono: true, right: false, sort: None },
                    Col { title: "第二组 TNT", width: 172.0, mono: true, right: false, sort: None },
                    Col { title: "总增量", width: 84.0, mono: true, right: true, sort: None },
                    Col { title: "到位所需tick", width: 104.0, mono: true, right: true, sort: Some(SortKey::FlightTick) },
                    Col { title: "偏差", width: 92.0, mono: true, right: true, sort: Some(SortKey::Dist) },
                ];
                if let Some(key) = self.sort_key {
                    rows.sort_by(|a, b| {
                        let ord = match key {
                            SortKey::BlastTick => a.1.blast_tick.cmp(&b.1.blast_tick),
                            SortKey::FlightTick => a.1.best_after_tick.cmp(&b.1.best_after_tick),
                            SortKey::Dist => a
                                .1
                                .dist
                                .partial_cmp(&b.1.dist)
                                .unwrap_or(std::cmp::Ordering::Equal),
                        };
                        let ord = if self.sort_asc { ord } else { ord.reverse() };
                        if key == SortKey::Dist {
                            ord.then(a.1.blast_tick.cmp(&b.1.blast_tick))
                        } else {
                            ord.then(
                                a.1.dist
                                    .partial_cmp(&b.1.dist)
                                    .unwrap_or(std::cmp::Ordering::Equal),
                            )
                        }
                    });
                }

                if let Some(idx) = self.selected {
                    if let Some(s) = self.results.get(idx).cloned() {
                        egui::TopBottomPanel::bottom("detail")
                            .exact_height(if self.flight.is_some() && !self.double_mode { 214.0 } else { 176.0 })
                            .frame(egui::Frame::none().fill(pal().bg))
                            .show_inside(ui, |ui| {
                                egui::Frame {
                                    fill: pal().card,
                                    stroke: Stroke::new(1.0_f32, pal().card_border),
                                    rounding: Rounding::same(10.0),
                                    inner_margin: egui::Margin::same(12.0),
                                    ..Default::default()
                                }
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("详细数据")
                                                .size(12.0)
                                                .color(pal().text)
                                                .strong(),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if !LITE
                                                    && ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(">").size(14.0),
                                                        )
                                                        .min_size(egui::vec2(28.0, 24.0)),
                                                    )
                                                    .on_hover_text("看这组布局的立体预览")
                                                    .clicked()
                                                {
                                                    // 按这一行结果现生成投影，再交给渲染器
                                                    let groups = [
                                                        litematic::GroupSpec {
                                                            x: s.g1.x,
                                                            j: s.y_view1,
                                                            z: s.g1.z,
                                                            count: s.g1.count,
                                                        },
                                                        litematic::GroupSpec {
                                                            x: s.g2.x,
                                                            j: s.y_view2,
                                                            z: s.g2.z,
                                                            count: s.g2.count,
                                                        },
                                                    ];
                                                    let path = data_dir()
                                                        .join("preview")
                                                        .join("result.litematic");
                                                    match litematic::write(&path, s.y_before, &groups, s.den) {
                                                        Ok(()) => {
                                                            self.preview_litematic = Some(path);
                                                            self.preview_err.clear();
                                                        }
                                                        Err(e) => {
                                                            self.preview_err =
                                                                format!("生成投影失败：{e}");
                                                        }
                                                    }
                                                    self.preview_open = true;
                                                    // 换结果就换代：旧图清空、旧渲染结果作废，重新出图
                                                    self.preview_gen = self.preview_gen.wrapping_add(1);
                                                    self.preview_imgs = vec![None, None, None, None];
                                                    self.preview_pending = 0;
                                                    self.preview_rx = None;
                                                    self.start_render();
                                                }
                                                ui.add_space(4.0);
                                                if ui
                                                    .button(
                                                        RichText::new("复制这条").size(11.5),
                                                    )
                                                    .clicked()
                                                {
                                                    ctx.copy_text(core::solution_text(idx, &s));
                                                    self.toast("已复制");
                                                }
                                                ui.add_space(4.0);
                                                let can_fly = !self.double_mode;
                                                let btn = egui::Button::new(
                                                    RichText::new("计算水平飞行").size(11.5).color(
                                                        if can_fly { pal().text } else { pal().dim },
                                                    ),
                                                );
                                                let resp = if can_fly {
                                                    ui.add(btn).on_hover_text(
                                                        "把这批 TNT 全摆在 +x/+z 同一侧，估算珍珠水平方向能飞多远",
                                                    )
                                                } else {
                                                    ui.add_enabled(false, btn).on_disabled_hover_text(
                                                        "双次上炸不支持：两组 TNT 同侧时水平动量的抵消关系跟单组不同",
                                                    )
                                                };
                                                if resp.clicked() {
                                                    let f = core::same_side_flight(&s);
                                                    self.flight = Some((idx, f));
                                                }
                                            },
                                        );
                                        ui.add_space(4.0);
                                        let busy = self.brute_rx.is_some();
                                        let b = egui::Button::new(
                                            RichText::new(if busy { "暴力进行中…" } else { "暴力验证" })
                                                .size(11.5)
                                                .color(if busy { pal().muted } else { pal().text }),
                                        );
                                        let r = if busy { ui.add_enabled(false, b) } else { ui.add(b) };
                                        if r.on_hover_text(
                                            "对这个 tick 做全枚举（不剪枝），几十秒；结果只在下面临时展示，不影响主结果",
                                        )
                                        .clicked()
                                        {
                                            self.run_brute(s.blast_tick);
                                        }
                                    });
                                    ui.add_space(6.0);
                                    let body = format!(
                                        "爆炸 tick {t}   第一组 {g1}   第二组 {g2}\n\
                                         爆炸前珍珠 Y {yb:.6}   v {vb:.6}   总增量 {td:.9}   爆炸后 v0 {v0:.9}\n\
                                         到位 tick {at}   y {y:.9}   v {v:.9}   偏差 {d:.1e}   目标 TNT Y 轴增量 {tt:.9}",
                                        t = s.blast_tick,
                                        g1 = s.label1(),
                                        g2 = s.label2(),
                                        yb = s.y_before,
                                        vb = s.v_before,
                                        td = s.total_delta,
                                        v0 = s.v_after0,
                                        at = s.best_after_tick,
                                        y = s.best_y,
                                        v = s.best_v,
                                        d = s.dist,
                                        tt = s.target_tnt_delta,
                                    );
                                    ui.label(
                                        RichText::new(body).size(12.0).color(pal().text).font(
                                            FontId::new(11.5, FontFamily::Monospace),
                                        ),
                                    );
                                    if let Some((fidx, f)) = self.flight {
                                        if fidx == idx && !self.double_mode {
                                            ui.add_space(6.0);
                                            ui.label(
                                                RichText::new(format!(
                                                    "x 飞行距离：{:.2} 格（{:.2} 区块）     z 飞行距离：{:.2} 格（{:.2} 区块）",
                                                    f.dist_x,
                                                    f.dist_x / 16.0,
                                                    f.dist_z,
                                                    f.dist_z / 16.0
                                                ))
                                                .size(12.0)
                                                .color(pal().ok)
                                                .font(FontId::new(11.5, FontFamily::Monospace)),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "按到位 {} tick、水平速度 {:.3} / {:.3} 格每 tick 估算（TNT 全在 +x/+z 同侧）",
                                                    f.ticks,
                                                    f.vx.abs(),
                                                    f.vz.abs()
                                                ))
                                                .size(10.5)
                                                .color(pal().dim),
                                            );
                                        }
                                    }
                                });
                            });
                    }
                }

                if rows.is_empty() {
                    ui.add_space(60.0);
                    ui.vertical_centered(|ui| {
                        let (title, sub) = if self.ran_once {
                            (
                                "没有匹配的结果",
                                "这组参数下没有 TNT 布局能让珍珠停在平射点，试着放宽偏移范围、tick 范围或动能区间",
                            )
                        } else {
                            (
                                "还没有结果",
                                "在左侧填入珍珠与目标参数，然后点「开始计算」",
                            )
                        };
                        ui.label(RichText::new(title).size(14.0).color(pal().muted));
                        ui.add_space(6.0);
                        ui.label(RichText::new(sub).size(11.5).color(pal().dim));
                    });
                } else {
                    let mut sort = (self.sort_key, self.sort_asc);
                    draw_table(ui, &cols, &rows, &mut self.selected, &mut sort);
                    self.sort_key = sort.0;
                    self.sort_asc = sort.1;
                }
            });

        // -------- 投影另存为（独立窗口，不能挂在 help 的 if 里）
        if let Some(mut path) = self.import_dialog.take() {
            let mut keep = true;
            let mut go = false;
            egui::Window::new("导入结果 TXT")
                .collapsible(false)
                .resizable(false)
                .default_width(520.0)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("粘贴或修改结果文件路径（只读本程序导出的格式）")
                            .size(11.5)
                            .color(pal().muted),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut path)
                            .desired_width(f32::INFINITY)
                            .font(FontId::new(11.5, FontFamily::Monospace)),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("导入").size(12.0)).clicked() {
                            go = true;
                        }
                        if ui.button(RichText::new("取消").size(12.0)).clicked() {
                            keep = false;
                        }
                    });
                });
            if go {
                self.import_txt(&path);
                keep = false;
            }
            if keep {
                self.import_dialog = Some(path);
            }
        }

        if let Some(mut path) = self.save_dialog.take() {
            let mut keep = true;
            let mut save = false;
            egui::Window::new("投影另存为")
                .collapsible(false)
                .resizable(false)
                .default_width(460.0)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("确认或修改保存路径（文件名可直接改）")
                            .size(11.5)
                            .color(pal().muted),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut path)
                            .desired_width(f32::INFINITY)
                            .font(FontId::new(11.5, FontFamily::Monospace)),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("保存").size(12.0)).clicked() {
                            save = true;
                        }
                        if ui.button(RichText::new("取消").size(12.0)).clicked() {
                            keep = false;
                        }
                    });
                });
            if save {
                match self.preview_litematic.clone() {
                    Some(src) => match std::fs::copy(&src, &path) {
                        Ok(_) => self.toast(format!("已保存到 {path}")),
                        Err(e) => self.toast(format!("保存失败：{e}")),
                    },
                    None => self.toast("还没有可保存的投影"),
                }
                keep = false;
            }
            if keep {
                self.save_dialog = Some(path);
            }
        }

        // -------- algorithm picker window
        if self.show_algo {
            let mut open = self.show_algo;
            egui::Window::new("选择算法")
                .open(&mut open)
                .default_width(400.0)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    let opts: [(u8, &str, &str); 3] = [
                        (
                            2,
                            "v1.2.0α（默认）",
                            "两段式配对：先按离理想目标远近打分，只模拟最好的几个。
和 v1.2.0 精度相同，全区间快一倍。",
                        ),
                        (
                            1,
                            "v1.2.0",
                            "闭式求理想初速 + 多目标配对，全部候选都模拟。
最稳，但双次全区间要 3.7 秒左右。",
                        ),
                        (
                            0,
                            "v1.1.0",
                            "粗扫估一个理想值，取 ±2 配对。最快，
双次可能漏掉更优解；单次上炸三档结果相同。",
                        ),
                    ];
                    for (v, title, desc) in opts {
                        let sel = self.algo == v;
                        if ui.radio(sel, RichText::new(title).size(12.5).color(pal().text)).clicked()
                        {
                            self.algo = v;
                        }
                        ui.label(RichText::new(desc).size(10.5).color(pal().muted));
                        ui.add_space(8.0);
                    }
                    ui.separator();
                    ui.checkbox(
                        &mut self.dev_mode,
                        RichText::new("开发者模式").size(11.5).color(pal().text),
                    );
                    if self.dev_mode {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("非专业人员请勿调整")
                                .size(11.0)
                                .color(pal().warn)
                                .strong(),
                        );
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("伙伴阈值").size(11.0).color(pal().text));
                            ui.add(
                                egui::Slider::new(&mut self.alpha_keep, 1..=36)
                                    .clamping(egui::SliderClamping::Always),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("配对窗口 ±").size(11.0).color(pal().text));
                            ui.add(
                                egui::Slider::new(&mut self.alpha_span, 1..=10)
                                    .clamping(egui::SliderClamping::Always),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("目标数上限").size(11.0).color(pal().text));
                            ui.add(
                                egui::Slider::new(&mut self.alpha_cap, 3..=48)
                                    .clamping(egui::SliderClamping::Always),
                            );
                        });
                        ui.add_space(4.0);
                        ui.checkbox(
                            &mut self.use_avx2,
                            RichText::new("AVX2 批量模拟（单次上炸，结果不变）").size(11.0).color(pal().text),
                        )
                        .on_hover_text(
                            "把 4 条候选的模拟合成一组并行跑，实测单次上炸快 3~4 倍；
                             运算顺序不变，输出与标量版逐位一致。",
                        );
                        ui.horizontal(|ui| {
                            ui.add_enabled(
                                false,
                                egui::Checkbox::new(&mut false, "GPU 加速（实验）"),
                            );
                            ui.label(RichText::new("不可用").size(10.0).color(pal().muted));
                        })
                        .response
                        .on_hover_text(
                            "本机探测：OpenCL 只有加载器、没有厂商 ICD；CUDA 只有驱动、没有 Toolkit；
                             而 GeForce 的 fp64 只有 fp32 的 1/64，贸然用 f32 会把偏差从 1e-13 拉到 1e-7。
                             所以暂不提供 GPU 后端。",
                        );
                        ui.label(
                            RichText::new(
                                "α 算法对每条候选只模拟「离目标最近」的前 N 个伙伴。
                                 N=3 是默认值；调到 36 等于不截断（最准最慢）。
                                 只在双次上炸 + α 算法下生效，且不写任何配置文件。
                                配对窗口默认 ±1、目标数默认 12；调大都会变慢，常见参数下收益很小。",
                            )
                            .size(10.5)
                            .color(pal().muted),
                        );
                    }
                });
            self.show_algo = open;
        }

        // -------- help window
        if self.show_help {
            let mut open = self.show_help;
            egui::Window::new("使用说明")
                .open(&mut open)
                .default_width(620.0)
                .default_height(560.0)
                .collapsible(false)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        // lite 版没有预览/导出，这一段说明就不显示
                        let text = if LITE {
                            match (HELP.find("【预览与导出】"), HELP.find("【计算水平飞行】")) {
                                (Some(a), Some(b)) if a < b => {
                                    format!("{}{}", &HELP[..a], &HELP[b..])
                                }
                                _ => HELP.to_string(),
                            }
                        } else {
                            HELP.to_string()
                        };
                        ui.label(RichText::new(text).size(12.0).color(pal().text));
                    });
                });
            self.show_help = open;
        }
    }
}

const CREDITS: &str =
    "QQDT1794 · CNLizii233 · Sea_Of_StarSSS · MliroLirrorsIngenuity · Lemon_miaow · FLYEMOJI";

const HELP: &str = "\
【参数】
珍珠 Y 坐标 / 珍珠 Y 动量：珍珠进入计算时的状态，从这一 tick 开始往后推演。
目的地 TNT Y：最终空爆珍珠那颗 TNT 的底部中心 Y（用 log tnt 读）。
平射点误差值：期望结果相对理论平射点的偏移，可正可负。
目的地 TNT 数量：模拟 0.97 炮口下对应数量的 TNT 会给珍珠多少 Y 轴动量（0 = 不算）。
穷举起始 / 结束 tick：从珍珠起点运动多少 tick 开始、到哪里结束。
X/Z 偏移像素：TNT 相对 0,0 的水平偏移范围；21 像素≈花盆炮口。
Y 最大偏移像素：TNT 底部最多比 floor(珍珠Y) 低多少像素（向下为正，同星海口径 j）。
勾选「允许负 Y 动量」后，同一个上限也用于反方向——即最多高出 floor(珍珠Y) 同样像素数。
每组 TNT 最大数量：单组 TNT 的偶数上限（实际使用时拆成两组对称摆放）。
动能范围：接近平射点时允许的珍珠 Y 动量区间。

【模式】
单次上炸：只用一组 TNT 把珍珠顶起来。
双次上炸：两组 TNT 在同一个 tick 同时爆炸，动量叠加；勾选「全部同高」后
两组 TNT 的 Y 轴偏移必须一致（等价于环形同高布局），否则可以一高一低。
预览里双次会摆成四组、各占一个角（两组各一条对角），单次只有两角。

【结果】
第一组 / 第二组：off(x,y,z) xN 表示 TNT 需要被墙挡在 x、z 像素处，数量 N。
Y 轴以「爆炸瞬间珍珠 Y 的整数部分」为基准，向下为正（同星海版口径）：
  y = 16 × (floor(珍珠Y) − TNT 底部 Y)
TNT 的搜索范围也直接用这个 y 表示，所以不再需要填地板高度。实际摆放要左右对称：
21,46,64 x4  |||  -21,46,-64 x4
总增量：这批 TNT 给珍珠的总 Y 轴动量增量。
爆炸前珍珠 Y / v：爆炸瞬间珍珠所在的 Y 与动量，用来核对结果对不对得上游戏里的位置。
到位所需tick / y / v / 偏差：爆炸后经过多少 tick 最接近平射点，以及当时的坐标、动量、偏差。
偏差用科学计数法显示（如 1.5e-9），越小越好。

【主题】
顶栏「主题」可选：跟随系统 / 亮色 / 暗色。只对本次运行生效，下次打开回到「跟随系统」；
跟随系统时随 Windows 的浅色/深色自动切换（包括运行中切换）。

【排序】
表头「tick」「到位所需tick」「偏差」都可以点：点一下按该列从小到大排，再点一下反过来。
默认就是按「偏差」升序，也就是最优解排第一。

【像素口径】
X/Z 与 QQDT 版一致：TNT 中心 = 偏移/16 - 0.49。
星海 Python 脚本里的水平 i 与这里的 x 差 16（x = i + 16）。
Y 轴则改用星海口径：以珍珠 Y 的整数部分为 0，向下为正，等于脚本里的 j。

【偏移方块】
偏移 = 16 − 方块碰撞。勾中后，结果的对应余数必须等于它，照着摆墙即可。
· 按偏移：水平约束 x/z 的余数，Y 约束 y 的余数，都可多选 + 全选。
· 按材料：同一材料的不同摆放合并成一类（紫水晶簇 = 偏移 9 与 3），勾中后两个方向一起约束。
锁链碰撞 9.5 → 偏移 6.5，非整数，默认不参与筛选。

【允许锁链】
勾选后偏移网格细化到 0.5 像素，能用到 6.5px 那一档（竖放铁链）。
只有 6.5px 有对应方块，其它 .5 位置摆不出来，搜索阶段就跳过，所以候选量只多约 6%，
但整轮搜索会慢 0~15%（Y/X 范围越大越明显）。实测多数参数下最好解的偏差不变，
留着当备选即可。

【预览与导出】
选中某条结果后点行尾的「>」，按这行参数现生成 .litematic 并渲染四个角度（约 2-4 秒）。
· 每次点开都会重新生成、重新渲染，换一行就是另一张图；渲染期间能看到进度条。
· 预览只画布局，不画红石；限位方块按各自的碰撞箱摆，不是完整方块。
· 个别方块预览会失真：部分方向的骷髅头渲染朝向存在问题、潮涌核心会渲染为整格方块、
  玻璃板/栅栏只剩柱子。这些是渲染器的限制，投影数据本身是对的，以游戏里摆出来为准。
· 「投影另存为…」：可选路径和文件名，默认存到桌面，名字是「月-日-秒-pearlup.litematic」。
· 渲染需要本机有 Java；java 路径可在预览面板顶部直接填。
  jar 和材质包已经内置，不需要另外准备。

【计算水平飞行】（仅单次上炸可用）
选中某条结果后点「计算水平飞行」：把这批 TNT 全摆到 +x/+z 同一侧（偏移和数量不变），
水平动量不再左右抵消，珍珠会斜着飞出去。程序给两个数——这段时间里 x / z 方向各飞
多远，1 格 = 1 方块，16 格 = 1 区块。飞行时长取该结果的「到位 tick」，水平速度每
tick 乘 0.99 衰减，所以距离 = 初速度 × 0.99 × (1 − 0.99^t) / 0.01。
双次上炸模式下这个按钮是灰的：两组 TNT 全同侧时水平动量的抵消关系跟单组完全不同。

【固定排除】
两项都常开、不再提供开关：旋转/镜像重复的结果合并成一条；偏移减 16 后为 -1 / -2 / -6 的位置
卡不出碰撞箱，直接不参与搜索。

【公式】
衰减 = 1 - 底心距离 / 8；方向 = 归一化(珍珠眼 - TNT 爆心)；
每个 TNT 的 Y 轴增量 = 衰减 × 方向.y；两组同 tick 叠加。
1.21.2+：v = (v - 0.03) × 0.99；1.20.5 前：v = v × 0.99 - 0.03。
";

// ---------------------------------------------------------------- fonts / main
/// 窗口/任务栏图标（生成脚本见 make_icon.py，256x256 RGBA 原始数据，免解码依赖）
fn load_icon() -> egui::IconData {
    egui::IconData {
        rgba: include_bytes!("../assets/icon_rgba.bin").to_vec(),
        width: 256,
        height: 256,
    }
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        "C:/Windows/Fonts/simhei.ttf",
        "C:/Windows/Fonts/Deng.ttf",
        "C:/Windows/Fonts/simkai.ttf",
        "C:/Windows/Fonts/simfang.ttf",
        "C:/Windows/Fonts/msyh.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("cjk".to_owned(), egui::FontData::from_owned(bytes).into());
            if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
                list.insert(0, "cjk".to_owned());
            }
            if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
                list.push("cjk".to_owned());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);
}

fn build_style(p: Palette) -> egui::Style {
    let mut style = egui::Style::default();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 26.0;
    style.text_styles = [
        (egui::TextStyle::Heading, FontId::new(19.0, FontFamily::Proportional)),
        (egui::TextStyle::Body, FontId::new(13.0, FontFamily::Proportional)),
        (egui::TextStyle::Button, FontId::new(13.0, FontFamily::Proportional)),
        (egui::TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
        (egui::TextStyle::Monospace, FontId::new(12.0, FontFamily::Monospace)),
    ]
    .into();

    let mut v = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.dark_mode = p.dark;
    v.panel_fill = p.bg;
    v.window_fill = p.window;
    v.extreme_bg_color = p.input_bg;
    v.faint_bg_color = p.faint;
    v.override_text_color = Some(p.text);
    v.selection.bg_fill = p.sel_bg;
    v.selection.stroke = Stroke::new(1.0_f32, p.text);
    v.window_rounding = Rounding::same(12.0);
    v.menu_rounding = Rounding::same(10.0);

    v.widgets.noninteractive.bg_fill = p.card;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.card_border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);

    v.widgets.inactive.bg_fill = p.input_bg;
    v.widgets.inactive.weak_bg_fill = p.input_bg;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.input_border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.inactive.rounding = Rounding::same(8.0);

    v.widgets.hovered.bg_fill = p.hover;
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.hovered_border);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.hovered.rounding = Rounding::same(8.0);

    v.widgets.active.bg_fill = p.active_bg;
    v.widgets.active.weak_bg_fill = p.active_bg;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.active.rounding = Rounding::same(8.0);

    v.widgets.open.bg_fill = p.input_bg;
    v.widgets.open.weak_bg_fill = p.input_bg;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.input_border);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text);

    style.visuals = v;
    style
}

/// 亮/暗两套样式都注册进 egui：切主题时由 egui 自己换，不会把我们的配色丢掉
fn install_styles(ctx: &egui::Context) {
    ctx.set_style_of(egui::Theme::Dark, build_style(Palette::dark()));
    ctx.set_style_of(egui::Theme::Light, build_style(Palette::light()));
}

/// 无界面模式：`--cli mode=single pearlY=94.98 destY=250 ...`
fn cli_mode(rest: &[String]) {
    let mut p = core::Params::default();
    for kv in rest {
        let Some((k, v)) = kv.split_once('=') else { continue };
        let f = |v: &str| v.parse::<f64>().unwrap_or(0.0);
        let i = |v: &str| v.parse::<i32>().unwrap_or(0);
        let mods = |v: &str| -> Vec<i32> { v.split(',').filter_map(|x| x.parse::<i32>().ok()).collect() };
        match k {
            "mode" => p.double_mode = v == "double",
            "same_y" => p.same_y = v == "1" || v == "true",
            "ver" => {
                p.version = match v {
                    "0" => McVersion::Pre1205,
                    "1" => McVersion::V1205,
                    _ => McVersion::V1212,
                }
            }
            "pearlY" => p.pearl_y = f(v),
            "pearlV" => p.pearl_v = f(v),
            "destY" => p.dest_tnt_y = f(v),
            "err" => p.error_value = f(v),
            "tc" => p.target_tnt_count = i(v),
            "t0" => p.start_tick = i(v),
            "t1" => p.end_tick = i(v),
            "minxz" => p.min_xz = i(v),
            "maxxz" => p.max_xz = i(v),
            "maxy" => p.max_y = i(v),
            "maxcnt" => p.max_count = i(v),
            "mink" => p.min_kinetic = f(v),
            "maxk" => p.max_kinetic = f(v),
            "out" => p.output_count = i(v).max(1) as usize,
            "negy" => p.allow_negative_y = v == "1",
            "chain" => p.den = if v == "1" { 2 } else { 1 },
            "algo" => p.algo = v.parse().unwrap_or(0),
            "keep" => p.alpha_keep = v.parse().unwrap_or(3),
            "span" => p.alpha_span = v.parse().unwrap_or(1),
            "tcap" => p.alpha_cap = v.parse().unwrap_or(12),
            "avx" => p.use_avx2 = v == "1",
            "thr" => p.threads = i(v).max(1) as usize,
            "hmod" => p.offset_mods = mods(v),
            "vmod" => p.y_mods = mods(v),
            _ => {}
        }
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicUsize::new(0));
    let res = core::search(&p, cancel, done);
    println!("flat={:.12}", res.flat_y);
    for s in &res.solutions {
        println!(
            "t={} g1={},{},{},{} g2={},{},{},{} total={:.12} dist={:.12} y={:.12} v={:.12} at={} yv={},{}/{:.4}",
            s.blast_tick,
            core::fmt_px(s.g1.x, s.den), s.g1.y, core::fmt_px(s.g1.z, s.den), s.g1.count,
            core::fmt_px(s.g2.x, s.den), s.g2.y, core::fmt_px(s.g2.z, s.den), s.g2.count,
            s.total_delta, s.dist, s.best_y, s.best_v, s.best_after_tick,
            s.y_view1, s.y_view2, s.y_before
        );
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(|s| s.as_str()) == Some("--bench-sim") {
        let n: usize = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(200_000);
        let (scalar, vector, same) = core::bench_sim(n);
        println!(
            "n={n}  标量 {:.1} ms  AVX2 {:.1} ms  加速 {:.2}x  逐位一致={}",
            scalar * 1000.0,
            vector * 1000.0,
            scalar / vector,
            same
        );
        std::process::exit(0);
    }

    if args.first().map(|s| s.as_str()) == Some("--import-check") {
        let path = args.get(1).cloned().unwrap_or_default();
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let (sols, marked) = core::parse_dump(&text);
        println!("标记={marked} 条数={}", sols.len());
        for (i, s) in sols.iter().take(3).enumerate() {
            println!(
                "  #{} tick={} g1={} g2={} total={:.9} dist={:.3e}  [c1={} c2={}]",
                i + 1, s.blast_tick, s.label1(), s.label2(), s.total_delta, s.dist, s.g1.count, s.g2.count
            );
        }
        std::process::exit(0);
    }

    if args.first().map(|s| s.as_str()) == Some("--cli") {
        cli_mode(&args[1..]);
        return Ok(());
    }
    if args.first().map(|s| s.as_str()) == Some("--render-litematic") {
        // --render-litematic IN OUT ROT SLANT（诊断用：验证内置资源与 java 调用）
        let java = java::resolve().unwrap_or_default();
        if java.is_empty() {
            eprintln!("找不到 java");
            std::process::exit(1);
        }
        // args[0]=子命令 args[1]=IN args[2]=OUT args[3]=ROT args[4]=SLANT
        let rot: f32 = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(45.0);
        let slant: f32 = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(36.0);
        let out_dir = std::path::Path::new(&args[2])
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| std::env::temp_dir());
        match renderer::render(&java, &args[1], rot, slant, &out_dir) {
            Ok(p) => println!("出图 {}", p.display()),
            Err(e) => {
                eprintln!("渲染失败：{e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    if args.first().map(|s| s.as_str()) == Some("--emit-litematic") {
        // --emit-litematic OUT x1 j1 z1 c1 x2 j2 z2 c2 珍珠Y
        let n = |i: usize| args[i].parse::<f64>().unwrap_or(0.0);
        let groups = [
            litematic::GroupSpec { x: n(2) as i32, j: n(3) as i32, z: n(4) as i32, count: n(5) as i32 },
            litematic::GroupSpec { x: n(6) as i32, j: n(7) as i32, z: n(8) as i32, count: n(9) as i32 },
        ];
        let den: i32 = args.get(11).and_then(|v| v.parse().ok()).unwrap_or(1);
        match litematic::write(std::path::Path::new(&args[1]), n(10), &groups, den) {
            Ok(()) => println!("写出 {}", args[1]),
            Err(e) => {
                eprintln!("失败：{e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    let options = eframe::NativeOptions {
        persist_window: false,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 726.0])
            .with_min_inner_size([1024.0, 600.0])
            .with_title(format!("{} · Pearl TNT Calculator", app_title()))
            .with_icon(load_icon()),
        ..Default::default()
    };
    eframe::run_native(
        &app_title(),
        options,
        Box::new(|cc| {
            install_fonts(&cc.egui_ctx);
            install_styles(&cc.egui_ctx);
            let mut app = App::default();
            if !LITE {
                // 只有完整版需要 java：lite 不做渲染，也就不必探测/ spawn 任何进程
                app.java_path = java::resolve().unwrap_or_default();
            }
            if std::env::var("PEARL_AUTORUN").is_ok() {
                app.start();
            }
            Ok(Box::new(app))
        }),
    )
}
