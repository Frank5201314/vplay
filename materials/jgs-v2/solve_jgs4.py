#!/usr/bin/env python3
"""第四版（多文件）：加入区域前排铁路 + 16 交叉口弧线。
铁路：y=6/y=10 全行；x=6/x=10 全列；中十字 y=8/x=8（[5,11]）；
前排线：T:y=5、B:y=11、L:x=5、R:x=11（均 [6,10] 区段）。
用法：python3 solve_jgs4.py file1.jgs [file2.jgs ...]"""
import collections, sys
from itertools import product

PIECE_RANK = {5: 9, 6: 8, 7: 7, 8: 6, 9: 5, 10: 4, 11: 3, 12: 2, 13: 1}
NAMES = {2: "旗", 3: "雷", 4: "炸", 5: "司", 6: "军", 7: "师", 8: "旅",
         9: "团", 10: "营", 11: "连", 12: "排", 13: "工"}
CAMP_LOCAL = {(1, 1), (1, 3), (2, 2), (3, 1), (3, 3)}
TEAM = {"T": 0, "B": 0, "L": 1, "R": 1}
JUNCTIONS = {(6, 6), (10, 6), (6, 10), (10, 10), (8, 6), (8, 10), (6, 8), (10, 8),
             (6, 5), (10, 5), (6, 11), (10, 11), (5, 6), (5, 10), (11, 6), (11, 10),
             (8, 5), (8, 11), (5, 8), (11, 8)}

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
    if y in (6, 10) and 0 <= x <= 16: return True
    if x in (6, 10) and 0 <= y <= 16: return True
    if y == 8 and 5 <= x <= 11: return True
    if x == 8 and 5 <= y <= 11: return True
    if y in (5, 11) and 6 <= x <= 10: return True
    if x in (5, 11) and 6 <= y <= 10: return True
    return False

def local_of(z, x, y, mir):
    if z == "T": return (5 - y, 10 - x if mir else x - 6)
    if z == "B": return (y - 11, 10 - x if mir else x - 6)
    if z == "L": return (5 - x, 10 - y if mir else y - 6)
    return (x - 11, 10 - y if mir else y - 6)

def is_camp_node(x, y):
    z = zone_of(x, y)
    return z is not None and local_of(z, x, y, False) in CAMP_LOCAL

def road_neighbors(x, y):
    nb = [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
    diag = [(x + 1, y + 1), (x - 1, y + 1), (x + 1, y - 1), (x - 1, y - 1)]
    if is_camp_node(x, y):
        nb += diag
    else:
        nb += [dd for dd in diag if is_camp_node(*dd)]
    p = {((6, 5), (5, 6)), ((10, 5), (11, 6)), ((6, 11), (5, 10)), ((10, 11), (11, 10))}
    for a, b in p:
        if (x, y) == a: nb.append(b)
        if (x, y) == b: nb.append(a)
    return [n for n in nb if is_node(*n)]

def seg_clear(a, b, board):
    (ax, ay), (bx, by) = a, b
    if (ax == bx) + (ay == by) != 1: return False
    sx, sy = (bx > ax) - (bx < ax), (by > ay) - (by < ay)
    n = abs(bx - ax) + abs(by - ay)
    return all((ax + sx * j, ay + sy * j) not in board for j in range(1, n)) \
        and all(on_rail(ax + sx * j, ay + sy * j) for j in range(1, n))

def rail_reach(f, board):
    seen = {f}
    q = collections.deque([f])
    while q:
        cx, cy = q.popleft()
        for nx, ny in ((cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)):
            if on_rail(nx, ny) and (nx, ny) not in board and (nx, ny) not in seen:
                seen.add((nx, ny)); q.append((nx, ny))
    return seen

def rail_path_ok(f, t, board, code):
    fx, fy = f; tx, ty = t
    if not (on_rail(*f) and on_rail(*t)): return False
    if code == 13:
        return t in rail_reach(f, board) and f != t
    if (fx == tx) + (fy == ty) == 1 and seg_clear(f, t, board):
        return True
    for j in JUNCTIONS:
        if j in board or j == f or j == t: continue
        if (j[0] == fx or j[1] == fy) and (j[0] == tx or j[1] == ty) \
                and (j[0] == fx) != (j[1] == fy) and (j[0] == tx) != (j[1] == ty) \
                and on_rail(*j) and seg_clear(f, j, board) and seg_clear(j, t, board):
            return True
    return False

def resolve_battle(ap, dp):
    if dp == 2: return "att"
    if ap == 4 or dp == 4: return "both"
    if dp == 3: return "att" if ap == 13 else "def"
    if ap == 3 or ap == 2: return "def"
    if PIECE_RANK[ap] > PIECE_RANK[dp]: return "att"
    if PIECE_RANK[ap] == PIECE_RANK[dp]: return "both"
    return "def"

def analyze(path):
    d = open(path, "rb").read()
    LAYOUTS = [d[20 + 88 * s + 40: 20 + 88 * s + 70] for s in range(4)]
    recs = []
    i = 0x19c
    while i + 10 <= len(d):
        recs.append((d[i], d[i + 1:i + 6], d[i + 6:i + 10], i)); i += 10
    HQ = {"T": {(7, 0), (9, 0)}, "B": {(7, 16), (9, 16)},
          "L": {(0, 7), (0, 9)}, "R": {(16, 7), (16, 9)}}

    def replay(zmap, mirrors):
        board, viol, battles, seq = {}, [], [], []
        for z in "RTLB":
            s = zmap[z]
            for idx, code in enumerate(LAYOUTS[s]):
                if code:
                    r, c = divmod(idx, 5)
                    mc = 4 - c if mirrors[z] else c
                    x, y = {"T": (6 + mc, 5 - r), "B": (6 + mc, 11 + r),
                            "L": (5 - r, 6 + mc), "R": (11 + r, 6 + mc)}[z]
                    board[(x, y)] = (z, code)
        for k, (m, p, pad, off) in enumerate(recs):
            if m != 0x5F:
                continue
            b1, fx, fy, tx, ty = p
            if not (is_node(fx, fy) and is_node(tx, ty)):
                viol.append(f"#{k} 越界 ({fx},{fy})->({tx},{ty})"); continue
            src, dst = board.get((fx, fy)), board.get((tx, ty))
            if src is None:
                viol.append(f"#{k} 起点无子 ({fx},{fy})->({tx},{ty})"); continue
            z, code = src
            if code in (2, 3):
                viol.append(f"#{k} ({fx},{fy})->({tx},{ty}) {z}{NAMES[code]}移动"); continue
            if (fx, fy) in HQ[z]:
                viol.append(f"#{k} ({fx},{fy})->({tx},{ty}) 司令部棋子移动"); continue
            lc = local_of(z, tx, ty, mirrors[z]) if zone_of(tx, ty) == z else None
            if dst is not None and TEAM[dst[0]] == TEAM[z]:
                viol.append(f"#{k} ({fx},{fy})->({tx},{ty}) 终点友方{dst[0]}{NAMES[dst[1]]}")
                continue
            if dst is not None and lc and lc in CAMP_LOCAL:
                viol.append(f"#{k} 吃行营中的子"); continue
            seq.append(z)
            if dst is None:
                legal = (tx, ty) in road_neighbors(fx, fy) or \
                    rail_path_ok((fx, fy), (tx, ty), board, code)
                if not legal:
                    viol.append(f"#{k} ({fx},{fy})->({tx},{ty}) 非法走法[{z}{NAMES[code]}]")
                    seq.pop(); continue
                board[(tx, ty)] = src
            else:
                res = resolve_battle(code, dst[1])
                battles.append((k, z, code, dst[0], dst[1], res, tx, ty))
                if res == "att":
                    board[(tx, ty)] = src
                elif res == "both":
                    del board[(tx, ty)]
                # def: defender stays
            del board[(fx, fy)]
        return viol, battles, seq

    results = []
    for rot in range(4):
        zmap = {"R": rot, "T": (rot + 1) % 4, "L": (rot + 2) % 4, "B": (rot + 3) % 4}
        for combo in product([False, True], repeat=4):
            mirrors = dict(zip("RTLB", combo))
            viol, battles, seq = replay(zmap, mirrors)
            # 亮旗交叉验证：尾字节旗位必须等于该映射下的真实旗位
            flagpen = 0
            for m, p, pad, off in recs:
                if m != 0x5F or pad == b"\x00\x00\x00\x00":
                    continue
                flags = set()
                for z in "RTLB":
                    s = zmap[z]
                    fi = [i for i, v in enumerate(LAYOUTS[s]) if v == 2]
                    if fi:
                        r, c = divmod(fi[0], 5)
                        mc = 4 - c if mirrors[z] else c
                        x, y = {"T": (6 + mc, 5 - r), "B": (6 + mc, 11 + r),
                                "L": (5 - r, 6 + mc), "R": (11 + r, 6 + mc)}[z]
                        flags.add((x, y))
                for q in ((pad[0], pad[1]), (pad[2], pad[3])):
                    if q != (0, 0) and q not in flags:
                        flagpen += 1
            results.append((len(viol) + flagpen, rot, mirrors, viol, battles, seq, zmap, flagpen))

    results.sort(key=lambda r: r[0])
    n5f = sum(1 for r in recs if r[0] == 0x5F)
    nF = sum(1 for r in recs if r[0] == 0xF5)
    print(f"\n===== {path} =====")
    print(f"记录 {len(recs)} 条（5f×{n5f} f5×{nF}），前3名：")
    for r in results[:3]:
        print(f"  违例+旗误 {r[0]:2d}（旗误{r[7]}）| rot={r[1]} | mirrors(RTLB)={r[2]} | 战斗 {len(r[4])}")
    score, rot, mirrors, viol, battles, seq, zmap, flagpen = results[0]
    print(f"最优: rot={rot} {zmap}  违例 {score - flagpen} 旗误 {flagpen}")
    for v in viol:
        print("  违例: " + v)
    print(f"走子方序列: {' '.join(seq[:60])}{' ...' if len(seq) > 60 else ''}")
    print(f"战斗 {len(battles)} 次: " + "; ".join(
        f"#{k}:{z1}{NAMES[p1]}×{z2}{NAMES[p2]}@({tx},{ty})={res}"
        for k, z1, p1, z2, p2, res, tx, ty in battles[:12]) + (" ..." if len(battles) > 12 else ""))
    for m, p, pad, off in recs:
        if m == 0x5F and pad != b"\x00\x00\x00\x00":
            print(f"  亮旗 0x{off:x}: {p.hex(' ')} + {pad.hex(' ')} → ({pad[0]},{pad[1]}) ({pad[2]},{pad[3]})")
    for m, p, pad, off in recs:
        if m == 0xF5:
            print(f"  f5 0x{off:x}: {p.hex(' ')}")


if __name__ == "__main__":
    args = sys.argv[1:]
    for b in args if args else ["tmp/replay1.jgs", "tmp/replay2.jgs", "tmp/replay3.jgs"]:
        analyze(b)
