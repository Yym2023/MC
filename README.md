# 珍珠上炸计算器 v1.2.0 · 源码包

这是打包成 exe 之前的完整工程，一份放齐，能直接 `cargo build` 复现。

## 目录

```
src/                 Rust 源码（约 5050 行）
  core.rs            物理与搜索引擎：爆炸衰减、三版本公式、候选生成、三档算法、剪枝、AVX2
  blocks.rs          方块碰撞表 → 偏移筛选与材料归并
  litematic.rs       按结果生成 .litematic（NBT + 连续位流 + gzip stored）
  renderer.rs        调渲染器 jar 出 PNG（内嵌 jar 与裁剪资源包；lite 版由 cfg 去掉）
  java.rs            探测 java、记 java_path.txt
  main.rs            egui 界面、预览面板、导入导出、CLI 出口
assets/              icon、minecraft-min.zip（裁剪材质包，144 个文件）
renderer/            litematic-standalone-renderer-0.2.8-entities.jar
tools/prune_pack.py  从原版资源包裁出 minecraft-min.zip 的脚本
Cargo.toml / Cargo.lock / build.rs / build.cmd
CHANGELOG-v1.2.0.md  相对 v1.1.0 的更新日志
变量与算法说明.md     常量、参数、算法、生成与渲染的口径
```

## 构建

需要 Rust（stable-x86_64-pc-windows-gnu）+ MinGW-w64 的 gcc 作链接器。

```bat
set "PATH=<mingw64>\bin;%USERPROFILE%\.cargo\bin;%PATH%"
set "TMP=%CD%\target\tmp"
set "TEMP=%CD%\target\tmp"
set "RUSTFLAGS=-C target-feature=+crt-static"
cargo build --release
```

`build.cmd` 已把上面这些封装好。两个要点：

- **TMP/TEMP 必须指到工作区内**，否则 gcc 报 `Cannot create temporary file … Permission denied`；
- `+crt-static` 保证 exe 不依赖 libgcc / libwinpthread，只依赖系统 DLL。

## 两个版本

| | 命令 | 体积 | 说明 |
|---|---|---|---|
| 完整版 | `build.cmd` | 5.0 MB | 含预览/导出，预览需要本机有 Java |
| lite 版 | `set PEARL_LITE=1 && build.cmd` | 4.4 MB | 纯计算 + 导入导出；cfg 去掉内嵌渲染资源，也不探测 java |

两版的计算部分完全相同（同一份 `core.rs`）。

## 内嵌资源怎么被找到

运行时按顺序找 `renderer.jar` 与 `minecraft-min.zip`：

```
%LOCALAPPDATA%\pearl-tnt-calculator\assets  →  exe 同目录\assets  →  exe 同目录  →  TEMP
```

都找不到就把内置的写出来，文件名带字节数指纹（如 `minecraft-min-60556.zip`）。想用外部资源覆盖，把同名文件放到 exe 旁边即可。

## 已知限制（属渲染器，不是数据错误）

- 部分方向的骷髅头渲染朝向不对；潮涌核心会被画成整格方块；玻璃板/栅栏只剩柱子。
- 铁链的细线是如实呈现（碰撞截面就是 3px）。
- 投影数据本身是对的，界面里也写了这句提示。
