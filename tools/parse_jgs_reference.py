import sys, struct, collections
d = open(sys.argv[1],'rb').read()
print("len", len(d), "magic", d[:10])
NAMES = {2:'旗',3:'雷',4:'炸',5:'司',6:'军',7:'师',8:'旅',9:'团',10:'营',11:'连',12:'排',13:'工'}
EXPECT = {2:1,3:3,4:2,5:1,6:1,7:2,8:2,9:2,10:2,11:3,12:3,13:3}
for s in range(4):
    base = 20 + 88*s
    hdr = d[base:base+20]
    name = d[base+20:base+40]
    lay = d[base+40:base+70]
    seat = struct.unpack_from('<I', hdr, 12)[0]
    v1, v2 = struct.unpack_from('<HH', hdr, 8)
    cnt = collections.Counter(x for x in lay if x)
    ok = dict(cnt)==EXPECT
    print(f"seat{s}: hdrseat={seat} v1={v1} v2={v2} counts_ok={ok} zeros_at={[i for i,x in enumerate(lay) if x==0]}")
    rows = [lay[r*5:(r+1)*5] for r in range(6)]
    for r,row in enumerate(rows):
        print("  row",r," ".join(NAMES.get(x,'·') for x in row))
    flag = [i for i,x in enumerate(lay) if x==2]
    mines = [i//5 for i,x in enumerate(lay) if x==3]
    bombs = [i//5 for i,x in enumerate(lay) if x==4]
    print("  flag idx",flag,"mine rows",mines,"bomb rows",bombs)
print("tail nonzero:", [(i,hex(b)) for i,b in enumerate(d) if i>=372 and b])
print("header bytes 0-27:", d[:28].hex(' '))
