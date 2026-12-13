#!/usr/bin/env python3
"""全盘校验：145 节点模型（4×30 区域 + 16 环线 + 9 中心）+ 铁路网络 + 走子回放。"""
import struct, collections, sys

d = open(sys.argv[1] if len(sys.argv) > 1 else "tmp/replay1.jgs", "rb").read()

NAMES = {2: "旗", 3: "雷", 4: "炸", 5: "司", 6: "军", 7: "师", 8: "旅",
         9: "团", 10: "营", 11: "连", 12: "排", 13: "工"}

# ---------- 145 节点模型 ----------
def zone_of(x, y):
    if 6 <= x <= 10 and 0 <= y <= 5: return "T"
    if 6 <= x <= 10 and 11 <= y <= 16: return "B"
    if 0 <= x <= 5 and 6 <= y <= 10: return "L"
    if 11 <= x <= 16 and 6 <= y <= 10: return "R"
    if 7 <= x <= 9 and 7 <= y <= 9: return "C"
    return None  # 环线节点属主由历史决定

def is_node(x, y):
    return zone_of(x, y) is not None or \
        (6 <= x <= 10 and y in (6, 10)) or (x in (6, 10) and 6 <= y <= 10)

def on_rail(x, y):
    if y in (6, 10) and 0 <= x <= 16: return True     # 上下横铁路（全宽）
    if x in (6, 10) and 0 <= y <= 16: return True     # 左右竖铁路（全高）
    if y == 8 and 5 <= x <= 11: return True           # 中横铁路穿中心
    if x == 8 and 5 <= y <= 11: return True           # 中竖铁路穿中心
    return False

# ---------- 布阵 → 初始盘面 ----------
# 局部槽位 (r=0前排..5大本营行, c=0..4) → 全局坐标（镜像方向未定，先取一种）
def slot_to_xy(seat, r, c):
    if seat == "T":  return (6 + c, 5 - r)
    if seat == "B":  return (6 + c, 11 + r)
    if seat == "L":  return (5 - r, 10 - c)   # y 镜像待定
    if seat == "R":  return (11 + r, 10 - c)  # y 镜像待定
    raise ValueError

board = {}  # (x,y) -> (owner, piece, slot)
for s, seat in enumerate(["T", "L", "B", "R"]):
    base = 20 + 88 * s
    lay = d[base + 40: base + 70]
    for idx, code in enumerate(lay):
        if code:
            r, c = divmod(idx, 5)
            board[slot_to_xy(seat, r, c)] = (seat, NAMES.get(code, "?"), idx)

# ---------- 提取记录 ----------
MOVE_START = 0x19c
recs = []
i = MOVE_START
while i + 10 <= len(d):
    m = d[i]
    recs.append((m, d[i+1:i+6], d[i+6:i+10], i))
    i += 10
print(f"records: {len(recs)} (from 0x{MOVE_START:x})")
print("move-section header 0x174..0x19c:", d[0x174:0x19c].hex(" "))

# ---------- 回放校验 ----------
TEAM = {"T": 0, "L": 1, "B": 0, "R": 1}  # 假设对角为队友 T-B, L-R
CYCLE = ["R", "T", "L", "B"]
problems = []
mover_seq = []
straight_ok = straight_bad = 0

for k, (m, p, pad, off) in enumerate(recs):
    if m == 0x5F:
        b1, fx, fy, tx, ty = p
        if pad != b"\x00\x00\x00\x00":
            problems.append(f"#{k} 0x{off:x} PAD!=0: {p.hex(' ')} + {pad.hex(' ')}")
        if not (is_node(fx, fy) and is_node(tx, ty)):
            problems.append(f"#{k} 0x{off:x} 非节点: ({fx},{fy})->({tx},{ty})")
            continue
        # 起点必须有子
        src = board.get((fx, fy))
        if src is None:
            problems.append(f"#{k} 0x{off:x} 起点({fx},{fy})无子")
            continue
        mover = src[0]
        mover_seq.append(mover)
        dst = board.get((tx, ty))
        if dst is not None:
            if TEAM[dst[0]] == TEAM[mover]:
                problems.append(f"#{k} 0x{off:x} 终点({tx},{ty})是友方 {dst[0]}{dst[1]}")
        # 移动
        del board[(fx, fy)]
        if dst is not None and TEAM[dst[0]] != TEAM[mover]:
            problems.append(f"#{k} 0x{off:x} 吃子: {mover}{src[1]} 吃 {dst[0]}{dst[1]} @({tx},{ty})  [b1={b1:02x}]")
            del board[(tx, ty)]
        board[(tx, ty)] = src
        # 直线铁路校验（长步）
        dx, dy = tx - fx, ty - fy
        if abs(dx) + abs(dy) > 2:
            if (dx == 0 or dy == 0) and all(on_rail(fx + (i_ * (1 if dx > 0 else -1)) if dy == 0 else fx,
                                                     fy + (i_ * (1 if dy > 0 else -1)) if dx == 0 else fy)
                                             for i_ in range(min(abs(dx), abs(dy)) + 1)):
                straight_ok += 1
            else:
                straight_bad += 1
                problems.append(f"#{k} 0x{off:x} 长步非直铁路: ({fx},{fy})->({tx},{ty}) [{src[1]}]")
    else:  # f5
        mover_seq.append(f"f5:{p.hex(' ')}")

# ---------- 走子顺序循环校验 ----------
seq = [z for z in mover_seq if isinstance(z, str) and len(z) == 1]
expect = []
for i_ in range(len(seq)):
    expect.append(CYCLE.index(seq[0]) if i_ == 0 else (expect[-1] + 1) % 4)
mismatch = [(i_, seq[i_], CYCLE[expect[i_]]) for i_ in range(len(seq)) if seq[i_] != CYCLE[expect[i_]]]
print(f"\n5f 记录 {sum(1 for r in recs if r[0]==0x5F)} 条, f5 记录 {sum(1 for r in recs if r[0]==0xF5)} 条")
print(f"直线铁路长步: {straight_ok} 合法 / {straight_bad} 不合法")
print(f"走子方序列前40: {' '.join(seq[:40])}")
print(f"循环不匹配数: {len(mismatch)} / {len(seq)}")
for i_, got, exp in mismatch[:12]:
    print(f"  #{i_}: 实际 {got} 期望 {exp}")

print(f"\n问题/事件清单 ({len(problems)}):")
for p_ in problems:
    print("  " + p_)

# f5 记录在序列中的位置
print("\nf5 记录上下文:")
for k, (m, p, pad, off) in enumerate(recs):
    if m == 0xF5:
        prev = next((f"{r[1][0]:02x}({r[1][1]},{r[1][2]})->({r[1][3]},{r[1][4]})" for j, r in enumerate(recs[:k][::-1]) if r[0] == 0x5F), "无")
        print(f"  #{k} 0x{off:x}: {p.hex(' ')}  | 上一条 5f: {prev}")
