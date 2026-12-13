"""Compose unchanged reference crop and actual Edge capture; never invent board graphics."""
import argparse
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--actual', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--status', choices=['pending', 'ready_for_review'], required=True)
    parser.add_argument('--empty', type=Path)
    parser.add_argument('--detail', type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    out = args.output.resolve()
    if not out.is_relative_to(root/'outputs'):
        parser.error('comparison must be written under outputs/')
    target = Image.open(root/'references/board-visual/qq_board_target.png').convert('RGB')
    actual = Image.open(args.actual).convert('RGB')
    # Crop spans the four armies and the central nine. Original image is retained unedited.
    target = target.crop((240, 45, 1265, 1073))
    canvas = Image.new('RGB', (1540, 860), '#f3f3eb')
    font = ImageFont.truetype('C:/Windows/Fonts/msyh.ttc', 24)
    small = ImageFont.truetype('C:/Windows/Fonts/msyh.ttc', 17)
    draw = ImageDraw.Draw(canvas)
    draw.text((30, 18), '用户提供的 QQ 原始参考', font=font, fill='#384a45')
    label = 'V-Play 开发图：后方铁路待裁定' if args.status == 'pending' else 'V-Play 0.1.1：待玩家验收'
    draw.text((795, 18), label, font=font, fill='#8d5930' if args.status == 'pending' else '#2d6652')
    for source, left in [(target, 20), (actual, 785)]:
        source.thumbnail((735, 735), Image.Resampling.LANCZOS)
        canvas.paste(source, (left+(735-source.width)//2, 65+(735-source.height)//2))
    draw.text((25, 815), '左：原始QQ截图裁切；右：运行中的Edge棋盘截图。右侧棋子为固定种子的合法合成布阵，不是JGS身份还原。', font=small, fill='#6f7969')
    out.parent.mkdir(parents=True, exist_ok=True)
    canvas.save(out)
    if args.detail:
        detail=args.detail.resolve()
        if not args.empty or not detail.is_relative_to(root/'outputs'):
            parser.error('--detail requires --empty and an output under outputs/')
        im=Image.open(args.empty).convert('RGB')
        ratio=im.width/992
        sheet=Image.new('RGB',(1500,930),'#f3f3eb');d=ImageDraw.Draw(sheet)
        d.text((25,15),'中央九宫与四处弧线（实际 Edge 局部放大）',font=font,fill='#384a45')
        d.text((835,15),'阵地：铁路、公路与行营',font=font,fill='#384a45')
        def paste_crop(world,left,top,width):
            crop=im.crop(tuple(round(v*ratio)for v in world));height=round(crop.height*width/crop.width)
            sheet.paste(crop.resize((width,height),Image.Resampling.LANCZOS),(left,top))
            return lambda x,y:(left+(x-world[0])*width/(world[2]-world[0]),top+(y-world[1])*width/(world[2]-world[0]))
        center=paste_crop((270,270,720,720),20,65,740)
        army=paste_crop((340,25,660,365),850,65,560)
        def callout(text,start,tip,color):
            d.text(start,text,font=small,fill=color)
            d.line((start[0]+12,start[1]+24,*tip),fill=color,width=3)
            d.ellipse((tip[0]-5,tip[1]-5,tip[0]+5,tip[1]+5),outline=color,width=3)
        callout('中央九宫', (275,355),center(496,496),'#326b6f')
        callout('④ 弧线', (40,90),center(370,370),'#9c5f37')
        callout('① 铁路', (1160,145),army(412,104),'#256687')
        callout('② 公路', (1155,275),army(496,132),'#917342')
        callout('③ 行营', (855,350),army(440,160),'#a15c36')
        d.text((30,835),'九个交汇棋位；弧线控制点不生成额外棋位。',font=small,fill='#5d7064')
        d.text((30,865),'普通棋子不可在直角处任意转弯；工兵使用同一铁路图寻路。',font=small,fill='#5d7064')
        d.text((845,700),'① 蓝色轨道与枕木：铁路',font=small,fill='#256687')
        d.text((845,735),'② 棕色细线：公路',font=small,fill='#917342')
        d.text((845,770),'③ 圆形边界：行营（安全岛）',font=small,fill='#a15c36')
        d.text((25,905),'来源：实际 Edge 空棋盘截图；仅裁切、放大与标注，未补画连接。V-Play 0.1.1 待玩家验收。',font=small,fill='#737c6a')
        sheet.save(detail)


if __name__ == '__main__':
    main()
