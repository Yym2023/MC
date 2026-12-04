//! 方块碰撞表（来自用户整理的 `方块碰撞.xlsx`）。
//!
//! 表的意思是：某个厚度/宽度（像素）的碰撞箱，能由哪些方块在水平/竖直方向提供。
//! 计算器里用到的换算：**偏移 = 16 − 碰撞厚度**。

/// 一行 = 一个碰撞厚度，以及能提供它的方块（`/` 分隔）
pub struct Row {
    pub collision: f32,
    pub horizontal: &'static str,
    pub vertical: &'static str,
}

pub const ROWS: &[Row] = &[
    Row { collision: 1.0, horizontal: "无", vertical: "地毯" },
    Row { collision: 2.0, horizontal: "无", vertical: "中继器/比较器" },
    Row { collision: 3.0, horizontal: "打开的活版门/梯子", vertical: "活版门" },
    Row { collision: 4.0, horizontal: "侧放的中型紫水晶芽", vertical: "中型紫水晶芽" },
    Row { collision: 5.0, horizontal: "侧放的大型紫水晶芽", vertical: "大型紫水晶芽" },
    Row {
        collision: 6.0,
        horizontal: "无",
        vertical: "阳光传感器/花盆顶部",
    },
    Row { collision: 7.0, horizontal: "侧放的紫水晶簇", vertical: "营火/紫水晶簇" },
    Row { collision: 8.0, horizontal: "侧放的头颅", vertical: "台阶/栅栏" },
    Row { collision: 9.0, horizontal: "玻璃板/铁栅栏", vertical: "切石机" },
    Row { collision: 9.5, horizontal: "竖放锁链", vertical: "平放锁链" },
    Row { collision: 10.0, horizontal: "竖放栅栏", vertical: "平放末地烛/平放避雷针" },
    Row { collision: 11.0, horizontal: "花盆/灯笼", vertical: "潮涌核心/滴水石锥" },
    Row { collision: 12.0, horizontal: "石墙", vertical: "附魔台/侧放的小型紫水晶芽" },
    Row {
        collision: 13.0,
        horizontal: "地上的紫水晶簇/铁砧顶部",
        vertical: "末地门框架/侧放的紫水晶簇",
    },
    Row { collision: 14.0, horizontal: "地上的砂轮", vertical: "箱子/横放砂轮顶部" },
    Row { collision: 15.0, horizontal: "箱子侧面/蜂蜜块", vertical: "蜂蜜块/草径/耕地" },
];

/// 去掉摆放方向修饰，归到同一材料
pub fn material_of(name: &str) -> &str {
    const PREFIX: [&str; 6] = ["地上的", "侧放的", "竖放的", "平放的", "横放的", "打开的"];
    const SUFFIX: [&str; 3] = ["侧面", "顶部", "底部"];
    let mut s = name;
    loop {
        let before = s;
        for p in PREFIX {
            if let Some(rest) = s.strip_prefix(p) {
                s = rest;
            }
        }
        for suf in SUFFIX {
            if let Some(rest) = s.strip_suffix(suf) {
                s = rest;
            }
        }
        if s == before || s.is_empty() {
            break;
        }
    }
    s
}

/// 16 − 碰撞；半像素的返回 None（计算器只支持整数偏移）
pub fn offset_of(collision: f32) -> Option<i32> {
    let o = 16.0 - collision;
    if (o - o.round()).abs() < 1e-6 {
        Some(o.round() as i32)
    } else {
        None
    }
}

/// 某碰撞厚度在两方向上的全部方块名（去重、保持顺序）
pub fn all_blocks(row: &Row) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for part in row.horizontal.split('/').chain(row.vertical.split('/')) {
        if part == "无" || out.iter().any(|x| *x == part) {
            continue;
        }
        out.push(part);
    }
    out
}

/// 全部材料 → 它能提供的整数偏移（去重升序）
pub fn materials() -> Vec<(&'static str, Vec<i32>)> {
    let mut out: Vec<(&'static str, Vec<i32>)> = Vec::new();
    for row in ROWS {
        let Some(off) = offset_of(row.collision) else { continue };
        for name in all_blocks(row) {
            let m = material_of(name);
            match out.iter_mut().find(|(k, _)| *k == m) {
                Some((_, v)) => {
                    if !v.contains(&off) {
                        v.push(off);
                    }
                }
                None => out.push((m, vec![off])),
            }
        }
    }
    for (_, v) in out.iter_mut() {
        v.sort_unstable(); // 偏移从小到大
    }
    // 材料列表按「最小偏移」从小到大排，读起来和 1..15 一致
    out.sort_by(|a, b| a.1.first().cmp(&b.1.first()).then(a.0.cmp(b.0)));
    out
}

/// 偏移值 → 该方向上能提供这个偏移的方块文本（水平 / 竖直分开，按偏移从小到大）
pub fn offset_rows(horizontal: bool) -> Vec<(i32, String)> {
    let mut out = Vec::new();
    for row in ROWS {
        let Some(off) = offset_of(row.collision) else { continue };
        let text = if horizontal { row.horizontal } else { row.vertical };
        if text == "无" {
            continue;
        }
        out.push((off, text.replace('/', "、")));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amethyst_cluster_merges() {
        // 紫水晶簇：竖直 7（营火/紫水晶簇）与 13（侧放的紫水晶簇），水平 13 / 7
        let m = materials();
        let (_, offs) = m.iter().find(|(k, _)| *k == "紫水晶簇").expect("紫水晶簇");
        assert_eq!(offs, &vec![3, 9]);
    }

    #[test]
    fn offset_is_16_minus_collision() {
        assert_eq!(offset_of(1.0), Some(15));
        assert_eq!(offset_of(7.0), Some(9));
        assert_eq!(offset_of(15.0), Some(1));
        assert_eq!(offset_of(9.5), None);
    }
}
