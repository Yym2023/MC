//! 调 litematica 渲染器 jar 出图（与 MCP 里用的是同一个 jar）

use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// CREATE_NO_WINDOW：不给子进程分配控制台窗口
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 四个固定视角：名字、rotation、slant
pub const ANGLES: [(&str, f32, f32); 4] = [
    ("等轴 45°", 45.0, 36.0),
    ("等轴 135°", 135.0, 36.0),
    ("正前", 0.0, 0.0),
    ("正侧", 90.0, 0.0),
];

/// java 的临时目录：ImageIO 读贴图时会往 java.io.tmpdir 写缓存文件，
/// 目录不存在或不可写时每张贴图都会取不到（渲染成紫黑格）。
/// 直接用输出目录下的 tmp —— 那里一定可写。
fn java_tmpdir(out_dir: &Path) -> PathBuf {
    let dir = out_dir.join("tmp");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// 渲染器 jar 与原版资源包直接编进 exe：换到别的机器只要给 java 就能出图。
#[cfg(not(pearl_lite))]
const JAR_BYTES: &[u8] = include_bytes!("../../litematic-mcp/assets/litematic-standalone-renderer-0.2.8-entities.jar");
#[cfg(pearl_lite)]
const JAR_BYTES: &[u8] = &[]; // lite 版不内嵌渲染资源

#[cfg(not(pearl_lite))]
const VANILLA_BYTES: &[u8] = include_bytes!("../assets/minecraft-min.zip");
#[cfg(pearl_lite)]
const VANILLA_BYTES: &[u8] = &[]; // lite 版不内嵌渲染资源


/// 外置的同名文件优先（方便手动换 jar），找不到就把内置的解到缓存目录
fn asset(name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    if bytes.is_empty() {
        return Err(format!("{name}：当前版本没有内置渲染资源（lite 版不含预览功能）"));
    }
    if let Some(p) = find_asset(name) {
        return Ok(p);
    }
    // 解出来的文件名带上字节数：旧版本残留的同名文件就不可能再冒充新资源
    let stem = name.rsplit_once('.').map(|(a, b)| (a.to_string(), b.to_string()));
    let stamped = match stem {
        Some((a, b)) => format!("{a}-{}.{b}", bytes.len()),
        None => format!("{name}-{}", bytes.len()),
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(base).join("pearl-tnt-calculator").join("assets"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.join("assets"));
            dirs.push(dir.to_path_buf());
        }
    }
    dirs.push(std::env::temp_dir().join("pearl-tnt-calculator"));

    let mut last_err = String::new();
    for dir in dirs {
        let path = dir.join(&stamped);
        if path.exists() {
            return Ok(path);
        }
        if std::fs::create_dir_all(&dir).is_err() {
            continue;
        }
        match std::fs::write(&path, bytes) {
            Ok(()) => return Ok(path),
            Err(e) => last_err = format!("写出 {stamped} 失败：{e}"),
        }
    }
    Err(if last_err.is_empty() {
        format!("找不到可写目录来落地 {stamped}")
    } else {
        last_err
    })
}

fn find_asset(name: &str) -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join(name));
            cands.push(dir.join("assets").join(name));
            cands.push(dir.join("..").join("litematic-mcp").join("assets").join(name));
            cands.push(dir.join("..").join("..").join("litematic-mcp").join("assets").join(name));
        }
    }
    cands.into_iter().find(|p| p.exists())
}

/// 渲染一张图，返回 PNG 路径
pub fn render(
    java: &str,
    litematic: &str,
    rotation: f32,
    slant: f32,
    out_dir: &Path,
) -> Result<PathBuf, String> {
    let jar = asset("litematic-standalone-renderer-0.2.8-entities.jar", JAR_BYTES)?;
    let vanilla = asset("minecraft-min.zip", VANILLA_BYTES)?;
    if std::env::var_os("PEARL_DEBUG").is_some() {
        eprintln!("[render] jar={} vanilla={} java={}", jar.display(), vanilla.display(), java);
    }
    if !Path::new(litematic).exists() {
        return Err(format!("找不到投影：{litematic}"));
    }
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let tmp = java_tmpdir(out_dir);
    let mut cmd = Command::new(java);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    if std::env::var_os("PEARL_DEBUG").is_some() {
        eprintln!("[render] args={:?}", cmd);
    }
    if std::env::var_os("PEARL_DEBUG").is_some() {
        let dbg = format!("{:?}", cmd);
        eprintln!("[render] cmd={dbg}");
    }
    let out = cmd
        .env("TEMP", tmp.clone())
        .env("TMP", tmp.clone())
        .arg(format!("-Djava.io.tmpdir={}", tmp.display()))
        .args(["-Djava.awt.headless=true", "-Xmx512m", "-XX:TieredStopAtLevel=1", "-XX:+UseSerialGC", "-XX:-UsePerfData", "-Xshare:auto", "-jar"])
        .arg(&jar)
        .arg("--input")
        .arg(litematic)
        .arg("--output")
        .arg(out_dir)
        .arg("--minecraft-jar")
        .arg(&vanilla)
        .arg("--resolution")
        .arg("900")
        .arg("--supersampling")
        .arg("1")
        .arg("--rotation")
        .arg(format!("{rotation}"))
        .arg("--slant")
        .arg(format!("{slant}"))
        .arg("--fill")
        .arg("0.78")
        .arg("--background")
        .arg("#121317")
        .output()
        .map_err(|e| format!("启动 java 失败：{e}"))?;
    if std::env::var_os("PEARL_DEBUG").is_some() {
        eprintln!("[render] rc={:?}", out.status.code());
        eprintln!("[stdout] {}", String::from_utf8_lossy(&out.stdout));
        eprintln!("[stderr] {}", String::from_utf8_lossy(&out.stderr));
    }
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = err.lines().rev().take(2).collect::<Vec<_>>().join(" ");
        return Err(if msg.trim().is_empty() {
            format!("渲染器退出码 {:?}", out.status.code())
        } else {
            msg
        });
    }
    let png = out_dir.join("isometric.png");
    if png.exists() {
        Ok(png)
    } else {
        Err("渲染器没有输出 PNG".to_string())
    }
}
