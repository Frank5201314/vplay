#!/usr/bin/env python3
"""分析带走子的 .jgs 复盘文件：布阵区 + 疑似走子区结构。"""
import struct, collections, sys

path = sys.argv[1] if len(sys.argv) > 1 else "replay1.jgs"
d = open(path, "rb").read()
print(f"len={len(d)} magic={d[:10]!r}")

NAMES = {2: "旗", 3: "雷", 4: "炸", 5: "司", 6: "军", 7: "师", 8: "旅",
         9: "团", 10: "营", 11: "连", 12: "排", 13: "工"}
EXPECT = {2: 1, 3: 3, 4: 2, 5: 1, 6: 1, 7: 2, 8: 2, 9: 2, 10: 2, 11: 3, 12: 3, 13: 3}

# ---------- 1. 座位块 ----------
for s in range(4):
    base = 20 + 88 * s
    raw = d[base + 20: base + 40]
    try:
        name = raw.split(b"\0")[0].decode("gbk")
    except UnicodeDecodeError:
        name = "HEX:" + raw.split(b"\0")[0].hex()
    seat_id = struct.unpack_from("<I", d, base + 12)[0]
    v1, v2 = struct.unpack_from("<HH", d, base + 8)
    lay = d[base + 40: base + 70]
    cnt = dict(collections.Counter(x for x in lay if x))
    ok = cnt == EXPECT
    rows = [lay[r * 5:(r + 1) * 5] for r in range(6)]
    board = "\n".join("     " + " ".join(NAMES.get(x, "·") for x in row) for row in rows)
    print(f"\nseat{s}: id={seat_id} score={v1}/{v2} name={name!r} counts_ok={ok}")
    print(board)

# ---------- 2. 走子区：找 marker 并测步长 ----------
MOVE_START = 20 + 88 * 4  # 372
tail = d[MOVE_START:]
markers = [(i, b) for i, b in enumerate(tail) if b in (0x5F, 0xF5)]
print(f"\n--- tail region: {len(tail)} bytes, {len(markers)} markers of 5f/f5 ---")

# 步长统计（相邻 marker 间隔）
gaps = collections.Counter(b - a for (a, _), (b, _) in zip(markers, markers[1:]))
print("marker gaps:", dict(sorted(gaps.items())))

# ---------- 3. 5区17x17棋盘模型 ----------
def zone_of(x, y):
    if 6 <= x <= 10 and 0 <= y <= 5: return "T"
    if 6 <= x <= 10 and 11 <= y <= 16: return "B"
    if 0 <= x <= 5 and 6 <= y <= 10: return "L"
    if 11 <= x <= 16 and 6 <= y <= 10: return "R"
    if 7 <= x <= 9 and 7 <= y <= 9: return "C"
    return None

def classify(fx, fy, tx, ty):
    if zone_of(fx, fy) is None or zone_of(tx, ty) is None:
        return "OFFBOARD"
    dx, dy = tx - fx, ty - fy
    if abs(dx) + abs(dy) == 1: return "step1"
    if abs(dx) == 1 and abs(dy) == 1: return "diag1"
    if abs(dx) + abs(dy) == 2: return "step2"
    return f"long({dx:+d},{dy:+d})"

# ---------- 4. 解析记录：[marker][b1..b5][4 zeros]，偏移0起 ----------
recs, bad = [], []
i = 0
unparsed = []
while i < len(tail):
    m = tail[i]
    if m in (0x5F, 0xF5) and i + 10 <= len(tail):
        payload = tail[i + 1: i + 6]
        pad = tail[i + 6: i + 10]
        recs.append((m, payload, pad, i))
        i += 10
    else:
        # 找下一个 marker
        nxt = next((j for j in range(i + 1, len(tail)) if tail[j] in (0x5F, 0xF5)), len(tail))
        unparsed.append((i, tail[i:nxt]))
        i = nxt

print(f"\nrecords parsed: {len(recs)}, unparsed gaps: {len(unparsed)}")
for off, chunk in unparsed:
    if any(chunk):
        print(f"  gap@{MOVE_START+off} (0x{MOVE_START+off:x}) len={len(chunk)}: {chunk[:24].hex(' ')}{'...' if len(chunk)>24 else ''}")

# ---------- 5. 5f 记录解释为 [t?, fx, fy, tx, ty] ----------
m5 = [r for r in recs if r[0] == 0x5F]
mF = [r for r in recs if r[0] == 0xF5]
print(f"\n5f records: {len(m5)}, f5 records: {len(mF)}")
print("\nidx  off     t?  from  to    dx,dy     class   fromzone->tozone")
zones_seq = []
for k, (m, p, pad, off) in enumerate(m5):
    b1, fx, fy, tx, ty = p
    z1, z2 = zone_of(fx, fy), zone_of(tx, ty)
    cls = classify(fx, fy, tx, ty)
    if z1: zones_seq.append(z1)
    flag = "" if all(x == 0 for x in pad) else " PAD!"
    print(f"{k:3d}  0x{MOVE_START+off:03x}  {b1:02x}  ({fx:2d},{fy:2d})->({tx:2d},{ty:2d}) ({tx-fx:+2d},{ty-fy:+2d})  {cls:12s} {z1}->{z2}{flag}")

print("\nf5 records payload:")
for k, (m, p, pad, off) in enumerate(mF):
    print(f"  0x{MOVE_START+off:03x}: {p.hex(' ')} pad={pad.hex(' ')}")

# 6. 座位循环检查
print("\nfrom-zone sequence (5f):", " ".join(zones_seq))
