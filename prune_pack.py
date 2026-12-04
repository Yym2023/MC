"""把原版资源包裁剪成只含用得上的方块：blockstates → models(含 parent) → textures。

用法: python tools/prune_pack.py <原版zip> <输出zip>
方块名从 src/litematic.rs 里 state("minecraft:xxx") 扫出来，另加 TNT / 末影珍珠实体用到的贴图。
"""
import io
import json
import re
import sys
import zipfile

SRC, DST = sys.argv[1], sys.argv[2]
src = io.open('src/litematic.rs', encoding='utf-8').read()
blocks = sorted(set(re.findall(r'state\("minecraft:([a-z_]+)"', src))) + ['tnt']

z = zipfile.ZipFile(SRC)
names = set(z.namelist())


def read_json(path):
    return json.loads(z.read(path)) if path in names else None


def refs_of(node, out):
    """从 variants / multipart 的任意层级里挖出 model 名"""
    if isinstance(node, dict):
        if 'model' in node and isinstance(node['model'], str):
            out.add(node['model'].replace('minecraft:', ''))
        for value in node.values():
            refs_of(value, out)
    elif isinstance(node, list):
        for item in node:
            refs_of(item, out)


def collect_model(name, models, textures):
    if name in models or not name.startswith('block/'):
        return
    data = read_json('assets/minecraft/models/%s.json' % name)
    if data is None:
        return
    models.add(name)
    if 'parent' in data:
        collect_model(data['parent'].replace('minecraft:', ''), models, textures)
    for value in (data.get('textures') or {}).values():
        # 纹理值有两种写法：字符串，或 {"sprite": "...", "force_translucent": true}
        if isinstance(value, dict):
            value = value.get('sprite')
        if isinstance(value, str) and not value.startswith('#'):
            textures.add(value.replace('minecraft:', ''))
    for element in data.get('elements', []):
        for face in (element.get('faces') or {}).values():
            tex = face.get('texture')
            if isinstance(tex, str) and not tex.startswith('#'):
                textures.add(tex.replace('minecraft:', ''))


models, textures = set(), set()
for block in blocks:
    state_json = read_json('assets/minecraft/blockstates/%s.json' % block)
    if state_json is None:
        print('  ! 没有 blockstate:', block)
        continue
    refs = set()
    for key in ('variants', 'multipart'):
        if key in state_json:
            refs_of(state_json[key], refs)
    for ref in refs:
        collect_model(ref, models, textures)

textures.add('item/ender_pearl')  # 末影珍珠实体
# 方块实体：箱子/头颅靠 entity 贴图渲染
if 'chest' in blocks:
    textures.add('entity/chest/normal')
if 'skeleton_skull' in blocks:
    textures.add('entity/skeleton/skeleton')

keep = ['pack.mcmeta']
for block in blocks:
    p = 'assets/minecraft/blockstates/%s.json' % block
    if p in names:
        keep.append(p)
for m in sorted(models):
    p = 'assets/minecraft/models/%s.json' % m
    if p in names:
        keep.append(p)
for t in sorted(textures):
    for ext in ('.png', '.mcmeta'):
        p = 'assets/minecraft/textures/%s%s' % (t, ext)
        if p in names:
            keep.append(p)

# 骷髅头：这个渲染器把「任何 skull」都画成一个整格方块，走的是
# entity/skeleton/skeleton.png 这张实体贴图（不做方块模型解析），
# 所以只保证贴图在包里；模型/blockstate 注入是无效的，不做。
if any('skull' in b for b in blocks):
    tex = 'assets/minecraft/textures/entity/skeleton/skeleton.png'
    if tex in set(z.namelist()):
        keep.append(tex)

keep_files = {p: z.read(p) for p in sorted(set(keep)) if p in set(z.namelist())}
with zipfile.ZipFile(DST, 'w', zipfile.ZIP_DEFLATED) as out:
    for p in sorted(keep_files):
        out.writestr(p, keep_files[p])

print('方块 %d | 模型 %d | 贴图 %d | 文件 %d' % (len(blocks), len(models), len(textures), len(keep_files)))
