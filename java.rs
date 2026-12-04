//! 本地 Java 探测与路径保存（渲染要调 litematic 渲染器 jar，需要 JRE）

use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// CREATE_NO_WINDOW：不给子进程分配控制台窗口（否则启动时会闪黑框）
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn quiet(cmd: &mut Command) -> &mut Command {
    cmd.creation_flags(CREATE_NO_WINDOW)
}

#[cfg(not(windows))]
fn quiet(cmd: &mut Command) -> &mut Command {
    cmd
}

fn config_file() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("java_path.txt")))
        .unwrap_or_else(|| PathBuf::from("java_path.txt"))
}

/// 读上次保存的路径
pub fn saved() -> Option<String> {
    std::fs::read_to_string(config_file())
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// 记住路径
pub fn save(path: &str) {
    let _ = std::fs::write(config_file(), path.trim());
}

fn runs(java: &str) -> bool {
    let mut cmd = Command::new(java);
    quiet(&mut cmd);
    cmd.arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// 自动探测：PATH → JAVA_HOME → 常见安装目录
pub fn detect() -> Option<String> {
    let mut probe = Command::new("where");
    quiet(&mut probe);
    if let Ok(out) = probe.arg("java").output() {
        if out.status.success() {
            if let Some(line) = String::from_utf8_lossy(&out.stdout).lines().next() {
                let p = line.trim().to_string();
                if !p.is_empty() && runs(&p) {
                    return Some(p);
                }
            }
        }
    }
    if let Ok(home) = std::env::var("JAVA_HOME") {
        let p = Path::new(&home).join("bin").join("java.exe");
        if p.exists() {
            return Some(p.display().to_string());
        }
    }
    let roots = [
        r"C:\Program Files\Java",
        r"C:\Program Files\Eclipse Adoptium",
        r"C:\Program Files\Microsoft",
        r"C:\Program Files\Zulu",
        r"C:\Program Files (x86)\Java",
        r"D:\Java",
    ];
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue };
        for e in rd.flatten() {
            let p = e.path().join("bin").join("java.exe");
            if p.exists() {
                return Some(p.display().to_string());
            }
        }
    }
    None
}

/// 当前可用路径：先看保存的，再自动探测
pub fn resolve() -> Option<String> {
    if let Some(p) = saved() {
        if runs(&p) {
            return Some(p);
        }
    }
    detect()
}
