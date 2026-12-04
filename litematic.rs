//! 按计算结果直接生成 .litematic 投影（结果预览 / 导出用）。
//!
//! 结构口径与 Python 侧 gen_litematic.py 一致：
//!   - 每组 TNT 周围三块：下方 Y 垫块 + x 轴限位 + z 轴限位；
//!   - 垫块压在两限位块的墙角下方；
//!   - 限位方块按「方块碰撞表」由偏移余数查表，方向性方块朝 TNT；
//!   - BlockStates 用连续位流写，调色板补到 bits ∈ {2,4,8}
//!     （Litematica 与打包的渲染器 jar 都能正确读）。
//!
//! gzip 只用 stored 块，省掉一个压缩库依赖；文件几百字节，大小无所谓。

use std::collections::BTreeMap;
use std::path::Path;

const PIXEL: f64 = 1.0 / 16.0;
const TNT_HALF: f64 = 0.49;

/// 一组 TNT 的布局参数（x/z 为像素偏移，j 为 Y 偏移，向下为正）
#[derive(Clone, Copy, Debug)]
pub struct GroupSpec {
    pub x: i32,
    pub j: i32,
    pub z: i32,
    pub count: i32,
}

type Props = Vec<(&'static str, String)>;
type BlockState = (&'static str, Props);
type Cell = (i32, i32, i32);

/// 每种方块完整的属性表。Litematica 存的是完整状态，只写一部分属性时
/// 渲染器按 state 找 blockstate 变体会失败（贴图退化成紫黑格）。
fn defaults(name: &str) -> &'static [(&'static str, &'static str)] {
    match name {
        "minecraft:glass_pane" | "minecraft:warped_fence" => &[
            ("east", "false"), ("north", "false"), ("south", "false"), ("west", "false"),
            ("waterlogged", "false"),
        ],
        "minecraft:cobblestone_wall" => &[
            ("up", "true"), ("east", "none"), ("north", "none"), ("south", "none"),
            ("west", "none"), ("waterlogged", "false"),
        ],
        "minecraft:warped_slab" => &[("type", "bottom"), ("waterlogged", "false")],
        "minecraft:warped_trapdoor" => &[
            ("facing", "north"), ("half", "bottom"), ("open", "false"),
            ("powered", "false"), ("waterlogged", "false"),
        ],
        "minecraft:repeater" => &[
            ("delay", "1"), ("facing", "north"), ("locked", "false"), ("powered", "false"),
        ],
        "minecraft:daylight_detector" => &[("inverted", "false"), ("power", "0")],
        "minecraft:campfire" => &[
            ("facing", "north"), ("lit", "false"), ("signal_fire", "false"),
            ("waterlogged", "false"),
        ],
        "minecraft:stonecutter" => &[("facing", "north")],
        "minecraft:end_rod" => &[("facing", "up")],
        "minecraft:conduit" => &[("waterlogged", "false")],
        "minecraft:chest" => &[("facing", "north"), ("type", "single"), ("waterlogged", "false")],
        "minecraft:amethyst_cluster"
        | "minecraft:medium_amethyst_bud"
        | "minecraft:large_amethyst_bud" => &[("facing", "up"), ("waterlogged", "false")],
        "minecraft:skeleton_skull" => &[("rotation", "8")],
        "minecraft:skeleton_wall_skull" => &[("facing", "north")],
        "minecraft:grindstone" => &[("face", "floor"), ("facing", "north")],
        "minecraft:end_portal_frame" => &[("eye", "false"), ("facing", "north")],
        _ => &[],
    }
}

/// 用默认值打底，再叠上表里指定的覆盖项
fn state(name: &'static str, overrides: &[(&'static str, &str)]) -> BlockState {
    let mut out: Props = defaults(name)
        .iter()
        .map(|(k, v)| (*k, v.to_string()))
        .collect();
    for (k, v) in overrides {
        match out.iter_mut().find(|p| p.0 == *k) {
            Some(slot) => slot.1 = v.to_string(),
            None => out.push((k, v.to_string())),
        }
    }
    (name, out)
}

/// 水平限位：偏移 % 16 → 碰撞 = 16 − 偏移 → 方块
fn side_block(offset: i32, den: f64) -> Result<BlockState, String> {
    // 偏移正负只表示方向，碰撞看的是到格边的距离，所以取绝对值再取模
    let px = (offset.abs() as f64 / den).rem_euclid(16.0);
    // 9.5（锁链）这种半像素档：碰撞 = 16 − 6.5 = 9.5，单独判
    if (px - 6.5).abs() < 1e-9 {
        return Ok(state("minecraft:iron_chain", &[("axis", "y")])); // 26.x 里 chain 已拆成 iron_chain/copper_chain
    }
    if (px - px.round()).abs() > 1e-9 {
        return Err(format!("偏移 {px}px 是半像素，但只有 6.5px 那一档有对应方块"));
    }
    let off = px.round() as i32 % 16;
    let collision = 16 - off;
    Ok(match collision {
        16 => state("minecraft:white_concrete", &[]),
        15 => state("minecraft:honey_block", &[]),
        14 => state("minecraft:grindstone", &[("face", "floor")]),
        13 => state("minecraft:amethyst_cluster", &[("facing", "up")]), // 地上的紫水晶簇：TNT 贴它的侧面
        12 => state("minecraft:cobblestone_wall", &[]),
        11 => state("minecraft:flower_pot", &[]),
        10 => state("minecraft:warped_fence", &[]),
        9 => state("minecraft:glass_pane", &[]),
        8 => state("minecraft:skeleton_wall_skull", &[("facing", "@toward")]), // 墙上骷髅头：8px 盒子在 facing 对侧
        7 => state("minecraft:amethyst_cluster", &[("facing", "@toward")]), // 侧放的：挂在背后的方块上
        5 => state("minecraft:large_amethyst_bud", &[("facing", "@toward")]),
        4 => state("minecraft:medium_amethyst_bud", &[("facing", "@toward")]),
        3 => state("minecraft:warped_trapdoor", &[("open", "true"), ("facing", "@toward")]),
        other => return Err(format!("水平偏移 {off}px（碰撞 {other}px）在方块碰撞表里没有对应方块")),
    })
}

/// 竖直垫块：需要的高度 = TNT 底面到所在格底的距离，换算成方块碰撞值。
/// j ≥ 0（TNT 在 floor 下方）：底面在格内离格顶 off，方块要垫 (16 − off)。
/// j < 0（TNT 在 floor 上方）：底面在格内离格底 off，方块本身就是 off 高。
fn pad_block(j: i32) -> Result<Option<BlockState>, String> {
    let off = j.abs() % 16;
    let collision = if j < 0 && off != 0 { off } else { 16 - off };
    if collision == 16 {
        return Ok(Some(state("minecraft:white_concrete", &[])));
    }
    Ok(Some(match collision {
        15 => state("minecraft:honey_block", &[]),
        14 => state("minecraft:chest", &[("facing", "north")]),
        13 => state("minecraft:end_portal_frame", &[]), // 末地传送门框架：13px 高、顶面宽，接触面更广
        12 => state("minecraft:enchanting_table", &[]),
        11 => state("minecraft:conduit", &[]),
        10 => state("minecraft:end_rod", &[("facing", "north")]), // 横放：y 6..10，顶面 10px
        9 => state("minecraft:stonecutter", &[]),
        8 => state("minecraft:warped_slab", &[("type", "bottom")]),
        7 => state("minecraft:amethyst_cluster", &[("facing", "up")]), // 竖直碰撞 7：站着的紫水晶簇，顶面 7px
        6 => state("minecraft:flower_pot", &[]), // 竖直碰撞 6：花盆顶部
        5 => state("minecraft:large_amethyst_bud", &[("facing", "@toward")]),
        4 => state("minecraft:medium_amethyst_bud", &[("facing", "@toward")]),
        3 => state("minecraft:warped_trapdoor", &[("open", "false")]),
        2 => state("minecraft:repeater", &[("delay", "1"), ("facing", "north")]),
        1 => state("minecraft:white_carpet", &[]),
        other => return Err(format!("Y 偏移 {off}px（碰撞 {other}px）在方块碰撞表里没有对应方块")),
    }))
}

/// 这些方块必须转向 TNT 才有正确的碰撞箱
fn orient(mut block: BlockState, toward: &str, away: &str) -> BlockState {
    // @toward：朝向 TNT（紫水晶：尖端对着 TNT，TNT 贴它的侧面/顶面）
    // @away：朝向背离 TNT 的那条格边（活板门：竖板要立在远离 TNT 的一侧才对得上偏移）
    for p in block.1.iter_mut() {
        if p.0 != "facing" {
            continue;
        }
        match p.1.as_str() {
            "@toward" => p.1 = toward.to_string(),
            "@away" => p.1 = away.to_string(),
            _ => {}
        }
    }
    block
}


/// 世界 Y → 投影局部 Y（基准 floor(珍珠Y) − 1，方块格才落在整数格上）
fn local_y(world_y: f64, floor_y: f64) -> f64 {
    world_y - (floor_y - 1.0)
}

pub struct Scene {
    cells: BTreeMap<Cell, BlockState>,
    tnt: Vec<[f64; 3]>,
    pub pearl: [f64; 3],
}

/// 把若干组 TNT 的布局算出来（不含序列化）
pub fn scene(pearl_y: f64, groups: &[GroupSpec], den: i32) -> Result<Scene, String> {
    let floor_y = pearl_y.floor();
    let mut cells: BTreeMap<Cell, BlockState> = BTreeMap::new();
    let mut tnt = Vec::new();

    let mut seen: Vec<(i32, i32, i32, usize)> = Vec::new();
    for (gi, g) in groups.iter().filter(|g| g.count > 0).enumerate() {
        // 两组可能是同一偏移的镜像（|x|、|z| 相同），只摆一次，免得格子重复堆叠
        let key = (g.x.abs(), g.j, g.z.abs(), gi % 2);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let tnt_bottom = local_y(floor_y - g.j as f64 * PIXEL, floor_y);
        let den = den.max(1) as f64;
        let base_x = g.x.abs() as f64 / den * PIXEL - TNT_HALF;
        let base_z = g.z.abs() as f64 / den * PIXEL - TNT_HALF;

        let sx = side_block(g.x, den)?;
        let sz = side_block(g.z, den)?;

        // 一组结果要摆成对角对称的两簇（水平动量抵消），所以每个组都出两份。
        // 双次上炸时两组各占一条对角：第二组用另一条对角，四簇正好落在四个角上，
        // 免得两组挤在同一条对角线上互相占格。
        let pair: [(f64, f64); 2] = if gi % 2 == 0 {
            [(1.0, -1.0), (-1.0, 1.0)]
        } else {
            [(1.0, 1.0), (-1.0, -1.0)]
        };
        for (sgn_x, sgn_z) in pair {
            let center_x = base_x * sgn_x;
            let center_z = base_z * sgn_z;

            let level_y = (tnt_bottom + TNT_HALF).floor() as i32;
            let wall_x = if center_x >= 0.0 {
                (center_x + TNT_HALF).floor() as i32
            } else {
                (center_x - TNT_HALF).ceil() as i32 - 1
            };
            let wall_z = if center_z >= 0.0 {
                (center_z + TNT_HALF).floor() as i32
            } else {
                (center_z - TNT_HALF).ceil() as i32 - 1
            };

            // @away（侧放的水晶）朝向指向 TNT —— 与用户手工投影里的一致；
            // 标了 up 的（地上的水晶）保持站立不动
            // 朝向 TNT / 背离 TNT 的两个方向，方块按自己的标记取用
            let toward_x = if center_x >= 0.0 { "west" } else { "east" };
            let toward_z = if center_z >= 0.0 { "north" } else { "south" };
            let away_x = if center_x >= 0.0 { "east" } else { "west" };
            let away_z = if center_z >= 0.0 { "south" } else { "north" };

            // TNT 在 x/z 上覆盖到的格子，按离中心由近到远排 —— 三个方块如果抢同一格，
            // 就顺延到相邻那格（那格同样贴着 TNT 的面）
            let span_axis = |center: f64| -> Vec<i32> {
                let lo = center - TNT_HALF;
                let hi = center + TNT_HALF;
                let mut v: Vec<i32> = (lo.floor() as i32..=((hi - 1e-9).floor() as i32)).collect();
                v.sort_by(|a, b| {
                    let da = (0.5 + *a as f64 - center).abs();
                    let db = (0.5 + *b as f64 - center).abs();
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                });
                v
            };
            let xs = span_axis(center_x);
            let zs = span_axis(center_z);

            let bx = orient(sx.clone(), toward_x, away_x);
            let bz = orient(sz.clone(), toward_z, away_z);
            let pad_state = pad_block(g.j)?.map(|p| orient(p, "up", "up"));

            // 三块方块必须各占一格：宁可让垫块换位置，也要保住两个水平限位。
            // 做法是把三者的候选格按优先级做穷举，取第一组互不冲突的组合
            // （等价于"发现被占用就把先放的方块挪走重来"）。
            let xc: Vec<(i32, i32, i32)> = zs.iter().map(|z| (wall_x, level_y, *z)).collect();
            let zc: Vec<(i32, i32, i32)> = xs.iter().map(|x| (*x, level_y, wall_z)).collect();
            let py = (tnt_bottom.ceil() as i32) - 1;
            let mut pc: Vec<(i32, i32, i32)> = Vec::new();
            for x in xs.iter() {
                for z in zs.iter() {
                    pc.push((*x, py, *z));
                }
            }
            pc.sort_by(|a, b| {
                let da = (a.0 as f64 + 0.5 - center_x).abs() + (a.2 as f64 + 0.5 - center_z).abs();
                let db = (b.0 as f64 + 0.5 - center_x).abs() + (b.2 as f64 + 0.5 - center_z).abs();
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            });

            // 先快照已占格，避免一边查一边改（借用冲突）
            let taken: Vec<(i32, i32, i32)> = cells.keys().cloned().collect();
            let is_free = |c: &(i32, i32, i32), extra: &[(i32, i32, i32)]| {
                !taken.contains(c) && !extra.contains(c)
            };

            let mut placed = false;
            for a in xc.iter() {
                if !is_free(a, &[]) {
                    continue;
                }
                for b in zc.iter() {
                    if !is_free(b, &[*a]) {
                        continue;
                    }
                    if pad_state.is_none() {
                        cells.insert(*a, bx.clone());
                        cells.insert(*b, bz.clone());
                        placed = true;
                        break;
                    }
                    if let Some(c) = pc.iter().find(|c| is_free(c, &[*a, *b])).cloned() {
                        cells.insert(*a, bx.clone());
                        cells.insert(*b, bz.clone());
                        cells.insert(c, pad_state.clone().unwrap());
                        placed = true;
                        break;
                    }
                }
                if placed {
                    break;
                }
            }
            if !placed {
                // 兜底：实在挤不下就按原样放，至少不丢方块
                if let Some(a) = xc.first() {
                    cells.entry(*a).or_insert_with(|| bx.clone());
                }
                if let Some(b) = zc.first() {
                    cells.entry(*b).or_insert_with(|| bz.clone());
                }
            }

            for _ in 0..(g.count / 2).max(1) {
                tnt.push([center_x, tnt_bottom, center_z]);
            }
        }
    }

    Ok(Scene {
        cells,
        tnt,
        pearl: [0.0, local_y(pearl_y, floor_y), 0.0],
    })
}

// ---------------------------------------------------------------- NBT
/// 最小的 NBT 写入器。注意：TAG_List 的元素**只有 payload**，不带 tag 字节和名字，
/// 所以命名标签和裸 payload 必须分开写。
struct Nbt(Vec<u8>);

impl Nbt {
    fn new() -> Self {
        Nbt(Vec::new())
    }

    fn str_payload(&mut self, s: &str) {
        self.0.extend_from_slice(&(s.len() as u16).to_be_bytes());
        self.0.extend_from_slice(s.as_bytes());
    }
    fn i16_payload(&mut self, v: i16) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn i32_payload(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn i64_payload(&mut self, v: i64) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn f32_payload(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn f64_payload(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }

    /// 写 tag 字节 + 名字（复合标签、命名标量用）
    fn head(&mut self, tag: u8, name: &str) {
        self.0.push(tag);
        self.str_payload(name);
    }
    fn int(&mut self, name: &str, v: i32) {
        self.head(3, name);
        self.i32_payload(v);
    }
    fn long(&mut self, name: &str, v: i64) {
        self.head(4, name);
        self.i64_payload(v);
    }
    fn short(&mut self, name: &str, v: i16) {
        self.head(2, name);
        self.i16_payload(v);
    }
    fn string(&mut self, name: &str, v: &str) {
        self.head(8, name);
        self.str_payload(v);
    }
    fn compound(&mut self, name: &str) {
        self.head(10, name);
    }
    fn end(&mut self) {
        self.0.push(0);
    }
    /// list 头：TAG_List + 名字 + 元素类型 + 长度
    fn list(&mut self, name: &str, elem: u8, len: usize) {
        self.head(9, name);
        self.0.push(elem);
        self.0.extend_from_slice(&(len as i32).to_be_bytes());
    }
    fn long_array(&mut self, name: &str, vals: &[i64]) {
        self.head(12, name);
        self.0.extend_from_slice(&(vals.len() as i32).to_be_bytes());
        for v in vals {
            self.i64_payload(*v);
        }
    }
    fn list_doubles(&mut self, name: &str, vals: &[f64]) {
        self.list(name, 6, vals.len());
        for v in vals {
            self.f64_payload(*v);
        }
    }
}

fn bits_for(len: usize) -> usize {
    // Litematica 的下限是 2 位，低于它会被读错
    let n = len.max(1) as u64;
    ((64 - (n - 1).leading_zeros()) as usize).max(2)
}

/// 连续位流：第 i 格占 [i*bits, i*bits+bits)，会跨 long 边界
fn pack_states(flat: &BTreeMap<usize, usize>, total: usize, bits: usize) -> Vec<i64> {
    let mut words = vec![0u64; (total * bits + 63) / 64];
    for (i, value) in flat {
        let bit = i * bits;
        let word = bit / 64;
        let offset = bit % 64;
        words[word] |= (*value as u64) << offset;
        if offset + bits > 64 {
            words[word + 1] |= (*value as u64) >> (64 - offset);
        }
    }
    words.into_iter().map(|w| w as i64).collect()
}

pub fn encode(scene: &Scene) -> Vec<u8> {
    // ---- 归一化到 0 起点 ----
    let mut min = (i32::MAX, i32::MAX, i32::MAX);
    let mut max = (i32::MIN, i32::MIN, i32::MIN);
    for &(x, y, z) in scene.cells.keys() {
        min = (min.0.min(x), min.1.min(y), min.2.min(z));
        max = (max.0.max(x), max.1.max(y), max.2.max(z));
    }
    let size = (max.0 - min.0 + 1, max.1 - min.1 + 1, max.2 - min.2 + 1);
    let total = (size.0 * size.1 * size.2) as usize;

    // ---- 调色板（补到 bits∈{2,4,8}，两种读法才一致）----
    let mut palette: Vec<BlockState> = vec![("minecraft:air", Vec::new())];
    let mut index: BTreeMap<BlockState, usize> = BTreeMap::new();
    for state in scene.cells.values() {
        if !index.contains_key(state) {
            index.insert(state.clone(), palette.len());
            palette.push(state.clone());
        }
    }
    while 64 % bits_for(palette.len()) != 0 {
        palette.push(("minecraft:air", Vec::new()));
    }
    let bits = bits_for(palette.len());

    let mut flat: BTreeMap<usize, usize> = BTreeMap::new();
    for (&(x, y, z), state) in scene.cells.iter() {
        let lx = x - min.0;
        let ly = y - min.1;
        let lz = z - min.2;
        let i = ((ly * size.2 + lz) * size.0 + lx) as usize;
        flat.insert(i, index[state]);
    }

    // ---- NBT ----
    let mut b = Nbt::new();
    b.compound("");
    b.int("Version", 7);
    b.int("MinecraftDataVersion", 4790);
    b.compound("Metadata");
    b.string("Name", "pearl-blast-preview");
    b.string("Author", "pearl-calculator");
    b.long("TimeCreated", 0);
    b.long("TimeModified", 0);
    b.int("TotalBlocks", scene.cells.len() as i32);
    b.int("TotalVolume", total as i32);
    b.int("RegionCount", 1);
    b.compound("EnclosingSize");
    b.int("x", size.0);
    b.int("y", size.1);
    b.int("z", size.2);
    b.end();
    b.end();

    b.compound("Regions");
    b.compound("main");
    b.compound("Size");
    b.int("x", size.0);
    b.int("y", size.1);
    b.int("z", size.2);
    b.end();
    b.compound("Position");
    b.int("x", min.0);
    b.int("y", min.1);
    b.int("z", min.2);
    b.end();

    b.list("BlockStatePalette", 10, palette.len());
    for (name, prop_list) in palette.iter() {
        // list 元素只有 payload：直接写子标签，不写 tag 字节和名字
        b.string("Name", name);
        if !prop_list.is_empty() {
            b.compound("Properties");
            for (k, v) in prop_list.iter() {
                b.string(k, v);
            }
            b.end();
        }
        b.end();
    }
    b.long_array("BlockStates", &pack_states(&flat, total, bits));

    b.list("Entities", 10, scene.tnt.len() + 1);
    for t in scene.tnt.iter() {
        b.string("id", "minecraft:tnt");
        b.short("Fuse", 1);
        b.list_doubles("Pos", &[t[0] - min.0 as f64, t[1] - min.1 as f64, t[2] - min.2 as f64]);
        b.list("Rotation", 5, 2);
        b.f32_payload(0.0);
        b.f32_payload(0.0);
        b.list_doubles("Motion", &[0.0, 0.0, 0.0]);
        b.end();
    }
    b.string("id", "minecraft:ender_pearl");
    b.list_doubles(
        "Pos",
        &[
            scene.pearl[0] - min.0 as f64,
            scene.pearl[1] - min.1 as f64,
            scene.pearl[2] - min.2 as f64,
        ],
    );
    b.list("Rotation", 5, 2);
    b.f32_payload(0.0);
    b.f32_payload(0.0);
    b.list_doubles("Motion", &[0.0, 0.0, 0.0]);
    b.end();

    b.list("TileEntities", 10, 0);
    b.list("PendingBlockTicks", 10, 0);
    b.list("PendingFluidTicks", 10, 0);
    b.end(); // main
    b.end(); // Regions
    b.end(); // root

    gzip_stored(&b.0)
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *slot = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc = table[((crc ^ byte as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

/// gzip（只用 stored 块），不引第三方压缩库
fn gzip_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
    if data.is_empty() {
        out.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
    } else {
        let chunks: Vec<&[u8]> = data.chunks(65535).collect();
        for (i, chunk) in chunks.iter().enumerate() {
            let last = i + 1 == chunks.len();
            out.push(if last { 1 } else { 0 });
            let len = chunk.len() as u16;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&(!len).to_le_bytes());
            out.extend_from_slice(chunk);
        }
    }
    out.extend_from_slice(&crc32(data).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out
}

/// 生成并写盘，返回路径
pub fn write(path: &Path, pearl_y: f64, groups: &[GroupSpec], den: i32) -> Result<(), String> {
    let scene = scene(pearl_y, groups, den)?;
    if scene.cells.is_empty() {
        return Err("没有生成任何方块".to_string());
    }
    let bytes = encode(&scene);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}
