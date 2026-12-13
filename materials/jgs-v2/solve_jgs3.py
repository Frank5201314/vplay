#!/usr/bin/env python3
"""第三版：普通棋子铁路移动 = 直线 或 在交叉口经弧线转一次弯。
交叉口：(6,6),(10,6),(6,10),(10,10),(8,6),(8,10),(6,8),(10,8)。
搜索 4 旋转 × 16 镜像，规则驱动回放。"""
import collections, sys
from itertools import product

d = open(sys.argv[1] if len(sys.argv) > 1 else "tmp/replay1.jgs", "rb").read()

PIECE_RANK = {5: 9, 6: 8, 7: 7, 8: 6, 9: 5, 10: 4, 11: 3, 12: 2, 13: 1}
NAMES = {2: "旗", 3: "雷", 4: "炸", 5: "司", 6: "军", 7: "师", 8: "旅",
         9: "团", 10: "营", 11: "连", 12: "排", 13: "工"}
CAMP_LOCAL = {(1, 1), (1, 3), (2, 2), (3, 1), (3, 3)}
HQ_LOCAL = {(5, 1), (5, 3)}
TEAM = {"T": 0, "B": 0, "L": 1, "R": 1}
JUNCTIONS = {(6, 6), (10, 6), (6, 10), (10, 10), (8, 6), (8, 10), (6, 8), (10, 8)}

def zone_of(x, y):
    if 6 <= x <= 10 and 0 <= y <= 5: return "T"
    if 6 <= x <= 10 and 11 <= y <= 16: return "B"
    if 0 <= x <= 5 and 6 <= y <= 10: return "L"
    if 11 <= x <= 16 and 6 <= y <= 10: return "R"
    if 7 <= x <= 9 and 7 <= y <= 9: return "C"
    return None

def is_node(x, y):
    return zone_of(x, y) is not None or \
        (6 <= x <= 10 and y in (6, 10)) or (x in (6, 10) and 6 <= y <= 10)

def on_rail(x, y):
    return (y in (6, 10) and 0 <= x <= 16) or (x in (6, 10) and 0 <= y <= 16) \
        or (y == 8 and 5 <= x <= 11) or (x == 8 and 5 <= y <= 11)

PASSES = [((5, 6), (6, 5)), ((10, 5), (11, 6)), ((5, 10), (6, 11)), ((10, 11), (11, 10))]

def local_of_zone(z, x, y):
    if z == "T": return (5 - y, x - 6)
    if z == "B": return (y - 11, x - 6)
    if z == "L": return (5 - x, y - 6)
    if z == "R": return (x - 11, y - 6)

def is_camp(zmap, x, y):
    z = zone_of(x, y)
    return z is not None and local_of_zone(z, x, y) in CAMP_LOCAL

def is_hq(zmap, x, y):
    z = zone_of(x, y)
    return z is not None and local_of_zone(z, x, y) in HQ_LOCAL

def road_ok(fx, fy, tx, ty, zmap):
    dx, dy = tx - fx, ty - fy
    if abs(dx) + abs(dy) == 1 and is_node(tx, ty): return True
    if abs(dx) == 1 and abs(dy) == 1:
        return is_camp(zmap, tx, ty) or is_camp(zmap, fx, fy) or \
            ((fx, fy), (tx, ty)) in PASSES or ((tx, ty), (fx, fy)) in PASSES
    return False

MOVE_START = 0x19c
recs = []
i = MOVE_START
while i + 10 <= len(d):
    recs.append((d[i], d[i+1:i+6], d[i+6:i+10], i))
    i += 10
moves = [(r[1][1], r[1][2], r[1][3], r[1][4]) for r in recs if r[0] == 0x5F]
LAYOUTS = [d[20 + 88 * s + 40: 20 + 88 * s + 70] for s in range(4)]

def engineer_reachable(board, fx, fy):
    seen, q = {(fx, fy)}, collections.deque([(fx, fy)])
    while q:
        x, y = q.popleft()
        for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            nx, ny = x + dx, y + dy
            if is_node(nx, ny) and on_rail(nx, ny) and on_rail(x, y) \
                    and (nx, ny) not in seen and (nx, ny) not in board:
                seen.add((nx, ny)); q.append((nx, ny))
    return seen

def rail_path_ok(fx, fy, tx, ty, board, code):
    """普通子：直线，或经一个交叉口转一次弯（弧线）。工兵：任意。"""
    if code == 13:
        return (tx, ty) in engineer_reachable(board, fx, fy)
    dx, dy = tx - fx, ty - fy
    def seg_clear(a, b):
        (ax, ay), (bx, by) = a, b
        sx = (bx > ax) - (bx < ax); sy = (by > ay) - (by < ay)
        n = max(abs(bx - ax), abs(by - ay))
        return all(on_rail(ax + sx * j, ay + sy * j) and (ax + sx * j, ay + sy * j) not in board
                   for j in range(1, n)) and on_rail(*a) and on_rail(*b) and (sx == 0 or sy == 0)
    if (dx == 0 or dy == 0) and on_rail(fx, fy) and on_rail(tx, ty):
        return seg_clear((fx, fy), (tx, ty))
    # 一次转弯：经交叉口 j 转一次弯（弧线）
    for j in JUNCTIONS:
        if j in board or j == (fx, fy) or j == (tx, ty): continue
        if on_rail(fx, fy) and on_rail(*j) and on_rail(tx, ty) \
                and (j[0] == fx or j[1] == fy) and (j[0] == tx or j[1] == ty) \
                and (j[0] == fx) != (j[1] == fy) and (j[0] == tx) != (j[1] == ty) \
                and seg_clear((fx, fy), j) and seg_clear(j, (tx, ty)):
            return True
    return False

def resolve_battle(ap, dp):
    if dp == 2: return "att"
    if ap == 4 or dp == 4: return "both"
    if dp == 3: return "att" if ap == 13 else "def"
    if ap in (2, 3): return "def"
    ra, rd = PIECE_RANK[ap], PIECE_RANK[dp]
    if ra > rd: return "att"
    if rd > ra: return "def"
    return "both"

def replay(zmap, mirrors):
    board = {}
    for z in "TLBR":
        lay, mir = LAYOUTS[zmap[z]], mirrors[z]
        for idx, code in enumerate(lay):
            if not code: continue
            r, c = divmod(idx, 5)
            if mir: c = 4 - c
            if z == "T":  x, y = 6 + c, 5 - r
            elif z == "B": x, y = 6 + c, 11 + r
            elif z == "L": x, y = 5 - r, 6 + c
            else:          x, y = 11 + r, 6 + c
            board[(x, y)] = (z, code)
    viol, battles, seq = [], [], []
    for k, (fx, fy, tx, ty) in enumerate(moves):
        tag = f"#{k} ({fx},{fy})->({tx},{ty})"
        if not (is_node(fx, fy) and is_node(tx, ty)):
            viol.append(tag + " 非节点"); continue
        src = board.get((fx, fy))
        if src is None:
            viol.append(tag + " 起点无子"); continue
        z, code = src
        if code in (2, 3):
            viol.append(tag + f" {z}{NAMES[code]}移动"); continue
        if is_hq(zmap, fx, fy):
            viol.append(tag + f" {z}司令部出发"); continue
        dst = board.get((tx, ty))
        if dst is not None:
            if TEAM[dst[0]] == TEAM[z]:
                viol.append(tag + f" 终点友方{dst[0]}{NAMES[dst[1]]}"); continue
            if is_camp(zmap, tx, ty):
                viol.append(tag + " 吃行营中的子"); continue
            res = resolve_battle(code, dst[1])
            battles.append((k, z, NAMES[code], dst[0], NAMES[dst[1]], res, tx, ty))
            seq.append(z)
            if res == "att": board[(tx, ty)] = src
            elif res == "def": pass
            else: del board[(tx, ty)]
            del board[(fx, fy)]
        else:
            ok = road_ok(fx, fy, tx, ty, zmap) or rail_path_ok(fx, fy, tx, ty, board, code)
            if not ok:
                viol.append(tag + f" 非法走法[{z}{NAMES[code]}]"); continue
            board[(tx, ty)] = src
            del board[(fx, fy)]
            seq.append(z)
    return viol, battles, seq

results = []
for rot in range(4):
    zmap = {"R": rot % 4, "T": (rot + 1) % 4, "L": (rot + 2) % 4, "B": (rot + 3) % 4}
    for combo in product([False, True], repeat=4):
        mirrors = dict(zip("RTLB", combo))
        viol, battles, seq = replay(zmap, mirrors)
        results.append((len(viol), rot, mirrors, viol, battles, seq, zmap))

results.sort(key=lambda r: r[0])
print("前5名:")
for r in results[:5]:
    print(f"  违例 {r[0]:2d} | rot={r[1]} | mirrors(RTLB)={r[2]} | 战斗 {len(r[4])}")

score, rot, mirrors, viol, battles, seq, zmap = results[0]
print(f"\n=== 最优 rot={rot} mirrors={mirrors} 违例 {score} ===")
print(f"区域→座位块: {zmap}  （R=首家）")
for v in viol: print("  违例: " + v)
print(f"\n走子方序列: {' '.join(seq)}")
print(f"\n战斗 {len(battles)} 次:")
for k, z1, p1, z2, p2, res, tx, ty in battles:
    print(f"  #{k}: {z1}{p1} 攻 {z2}{p2} @({tx},{ty}) -> {res}")
print("\n尾字节非零的 5f（疑亮旗）:")
for m, p, pad, off in recs:
    if m == 0x5F and pad != b"\x00\x00\x00\x00":
        print(f"  0x{off:x}: {p.hex(' ')} + {pad.hex(' ')}  → 坐标对 ({pad[2]},{pad[3]}) ({pad[0]},{pad[1]})")
