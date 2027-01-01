"""Generate FurrOS branding: logo, wallpapers, boot splashes, plymouth assets."""
import math
import random
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

REPO = Path(__file__).resolve().parents[1]
ART = REPO / "art"
OUT = REPO / "brand"
OUT.mkdir(parents=True, exist_ok=True)

# Palette taken from the character: striped sweater, eyes, collar, hearts
BLACK = (18, 12, 16)
MAROON = (120, 28, 44)
RED = (226, 58, 68)
CYAN = (127, 240, 240)
PINK = (255, 140, 190)
CREAM = (255, 236, 214)
PURPLE = (190, 150, 255)
WHITE = (255, 255, 255)

F_TITLE = r"C:\Windows\Fonts\seguibl.ttf"
F_UI = r"C:\Windows\Fonts\segoeuib.ttf"


def font(path, size):
    if path in (F_TITLE, F_UI) and not Path(path).exists():
        # The Windows artwork uses Segoe. Linux can use the shipped Nunito weights.
        name = "Nunito-900.ttf" if path == F_TITLE else "Nunito-800.ttf"
        path = str(REPO / "src/installer/ui/resources" / name)
    return ImageFont.truetype(path, size)


# ---------- primitives ----------
def bolt(d, cx, cy, s, fill, outline=None, width=0):
    pts = [(-0.15, -1), (0.45, -1), (0.1, -0.15), (0.5, -0.15), (-0.35, 1), (-0.05, 0.15), (-0.45, 0.15)]
    pts = [(cx + x * s, cy + y * s) for x, y in pts]
    d.polygon(pts, fill=fill, outline=outline, width=width)


def paw(d, cx, cy, s, fill, outline=None, width=0, angle=0.0):
    def rot(x, y):
        a = math.radians(angle)
        return cx + (x * math.cos(a) - y * math.sin(a)) * s, cy + (x * math.sin(a) + y * math.cos(a)) * s

    def ell(x, y, rx, ry):
        px, py = rot(x, y)
        d.ellipse([px - rx * s, py - ry * s, px + rx * s, py + ry * s], fill=fill, outline=outline, width=width)

    ell(0, 0.35, 0.62, 0.52)
    for x, y in [(-0.72, -0.25), (-0.27, -0.72), (0.27, -0.72), (0.72, -0.25)]:
        ell(x, y, 0.22, 0.29)


def bone(d, cx, cy, s, fill, outline=None, width=0, angle=0.0):
    a = math.radians(angle)
    ux, uy = math.cos(a), math.sin(a)
    vx, vy = -uy, ux
    L, T, R = 0.9 * s, 0.22 * s, 0.26 * s
    quad = [(cx - ux * L + vx * T, cy - uy * L + vy * T), (cx + ux * L + vx * T, cy + uy * L + vy * T),
            (cx + ux * L - vx * T, cy + uy * L - vy * T), (cx - ux * L - vx * T, cy - uy * L - vy * T)]
    for sgn in (-1, 1):
        for side in (-1, 1):
            bx = cx + sgn * ux * L + side * vx * R * 0.85
            by = cy + sgn * uy * L + side * vy * R * 0.85
            d.ellipse([bx - R, by - R, bx + R, by + R], fill=fill, outline=outline, width=width)
    d.polygon(quad, fill=fill)


def star(d, cx, cy, s, fill, outline=None, width=0, angle=0.0):
    pts = []
    for i in range(10):
        r = s if i % 2 == 0 else s * 0.45
        a = math.radians(angle + i * 36 - 90)
        pts.append((cx + r * math.cos(a), cy + r * math.sin(a)))
    d.polygon(pts, fill=fill, outline=outline, width=width)


def heart(d, cx, cy, s, fill):
    pts = []
    for i in range(80):
        t = 2 * math.pi * i / 80
        x = 16 * math.sin(t) ** 3
        y = -(13 * math.cos(t) - 5 * math.cos(2 * t) - 2 * math.cos(3 * t) - math.cos(4 * t))
        pts.append((cx + x * s / 17, cy + y * s / 17))
    d.polygon(pts, fill=fill)


def gradient(w, h, top, bottom):
    img = Image.new("RGB", (w, h))
    d = ImageDraw.Draw(img)
    for y in range(h):
        t = y / max(h - 1, 1)
        d.line([(0, y), (w, y)], fill=tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3)))
    return img


def stripes(img, color, alpha, width, angle_shift):
    """Sweater stripes, diagonal."""
    w, h = img.size
    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    for x in range(-h, w + h, width * 2):
        d.polygon([(x, 0), (x + width, 0), (x + width - angle_shift, h), (x - angle_shift, h)], fill=color + (alpha,))
    img.alpha_composite(layer)


def scatter(img, seed, n, alpha=40):
    rnd = random.Random(seed)
    w, h = img.size
    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    for _ in range(n):
        x, y = rnd.uniform(0, w), rnd.uniform(0, h)
        s = rnd.uniform(14, 46) * w / 1920
        kind = rnd.choice("pbshz")
        col = rnd.choice([CYAN, PINK, CREAM, RED, PURPLE]) + (alpha,)
        if kind == "p":
            paw(d, x, y, s, col, angle=rnd.uniform(-40, 40))
        elif kind == "b":
            bone(d, x, y, s, col, angle=rnd.uniform(0, 180))
        elif kind == "s":
            star(d, x, y, s, col, angle=rnd.uniform(0, 72))
        elif kind == "h":
            heart(d, x, y, s, col)
        else:
            bolt(d, x, y, s, col)
    img.alpha_composite(layer)


# ---------- logo ----------
LOGO_ASCII = r"""
$1         ▄███▄     ▄███▄
$1         █████     █████
$1  ▄███▄   ▀▀▀       ▀▀▀   ▄███▄
$1  █████                   █████
$1   ▀▀▀     ▄▄▄█████▄▄▄     ▀▀▀
$1        ▄██████$2▄▄▄▄$1██████▄
$1       ████████$2▄██▀$1████████
$1      ████████$2▄██████$1███████
$1      ██████████$2▄██▀$1████████
$1       ███████$2▄█▀$1██████████
$1        ▀██████████████████▀
$1           ▀▀▀▀▀▀▀▀▀▀▀▀▀
"""
PAW = (255, 244, 236)   # cream fur
BOLT = RED


def ascii_grid():
    """ASCII paw -> 2D grid of colours; every char is 1 px wide and 2 px tall (▀ top, ▄ bottom, █ both)."""
    rows = [l for l in LOGO_ASCII.strip("\n").split("\n")]
    cells = []
    for line in rows:
        col, x, out = PAW, 0, []
        i = 0
        while i < len(line):
            if line.startswith("$1", i):
                col = PAW; i += 2; continue
            if line.startswith("$2", i):
                col = BOLT; i += 2; continue
            out.append((line[i], col))
            i += 1
        cells.append(out)
    w = max(len(r) for r in cells)
    grid = [[None] * w for _ in range(len(cells) * 2)]
    for y, r in enumerate(cells):
        for x, (ch, col) in enumerate(r):
            if ch in "█▀":
                grid[y * 2][x] = col
            if ch in "█▄":
                grid[y * 2 + 1][x] = col
    # trim empty borders
    ys = [y for y, r in enumerate(grid) if any(r)]
    xs = [x for x in range(w) if any(grid[y][x] for y in range(len(grid)))]
    return [row[xs[0]:xs[-1] + 1] for row in grid[ys[0]:ys[-1] + 1]]


def logo(size=1024):
    grid = ascii_grid()
    gh, gw = len(grid), len(grid[0])
    # chars are ~2x taller than wide, so a cell is 1 wide : 1 tall after the half-block split
    cell = int(size * 0.84 / max(gw, gh))
    art = Image.new("RGBA", (gw * cell, gh * cell), (0, 0, 0, 0))
    d = ImageDraw.Draw(art)
    for y, row in enumerate(grid):
        for x, col in enumerate(row):
            if col:
                d.rectangle([x * cell, y * cell, (x + 1) * cell - 1, (y + 1) * cell - 1], fill=col + (255,))
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ox, oy = (size - art.width) // 2, (size - art.height) // 2
    alpha = Image.new("L", (size, size), 0)
    alpha.paste(art.split()[3], (ox, oy))
    ink = alpha.filter(ImageFilter.MaxFilter(max(3, (size // 40) | 1)))
    shadow = ink.filter(ImageFilter.GaussianBlur(size / 80))
    img.paste((0, 0, 0, 140), (size // 60, size // 45), shadow)
    img.paste(BLACK + (255,), (0, 0), ink)
    img.alpha_composite(art, (ox, oy))
    return img


def wordmark(h=220):
    f = font(F_TITLE, h)
    t1, t2 = "Furr", "OS"
    w1 = f.getlength(t1)
    w2 = f.getlength(t2)
    img = Image.new("RGBA", (int(w1 + w2 + h * 0.4), int(h * 1.45)), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    o = max(4, h // 18)
    for txt, x, col in [(t1, h * 0.1, WHITE), (t2, h * 0.1 + w1, RED)]:
        d.text((x, h * 0.05), txt, font=f, fill=col, stroke_width=o, stroke_fill=BLACK)
    return img


def lockup(h=220):
    lg = logo(int(h * 1.9))
    wm = wordmark(h)
    img = Image.new("RGBA", (lg.width + wm.width, max(lg.height, wm.height)), (0, 0, 0, 0))
    img.alpha_composite(lg, (0, (img.height - lg.height) // 2))
    img.alpha_composite(wm, (lg.width - int(h * 0.15), (img.height - wm.height) // 2 + int(h * 0.05)))
    return img


def paste_center(base, layer, cx, cy):
    base.alpha_composite(layer, (int(cx - layer.width / 2), int(cy - layer.height / 2)))


# ---------- wallpapers ----------
def wall_default(w=1920, h=1080, name="furros-default"):
    img = gradient(w, h, (40, 10, 22), BLACK).convert("RGBA")
    stripes(img, MAROON, 70, int(w / 16), int(w / 10))
    scatter(img, 7, 140, 45)
    glow = Image.new("RGBA", img.size, (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse([w * 0.25, h * 0.15, w * 0.75, h * 0.85], fill=CYAN + (45,))
    img.alpha_composite(glow.filter(ImageFilter.GaussianBlur(w / 12)))
    lk = lockup(int(h * 0.16))
    paste_center(img, lk, w / 2, h * 0.47)
    sub = font(F_UI, int(h * 0.028))
    d = ImageDraw.Draw(img)
    txt = "~ arch-based  •  good dogs only ~"
    d.text((w / 2, h * 0.66), txt, font=sub, fill=CREAM, anchor="mm", stroke_width=3, stroke_fill=BLACK)
    img.convert("RGB").save(OUT / f"{name}.png")
    return img


def wall_pink(w=1920, h=1080):
    img = gradient(w, h, (255, 214, 232), (230, 190, 255)).convert("RGBA")
    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    for y in range(0, h + 120, 120):
        for x in range(0, w + 120, 120):
            heart(d, x + (60 if (y // 120) % 2 else 0), y, 30, (255, 255, 255, 90))
    img.alpha_composite(layer)
    scatter(img, 11, 40, 90)
    lk = lockup(int(h * 0.15))
    paste_center(img, lk, w / 2, h / 2)
    img.convert("RGB").save(OUT / "furros-bubblegum.png")


def wall_from_thumb(src, name, w=1920, h=1080, accent=CYAN):
    th = Image.open(src).convert("RGB")
    # blurred fill + sharp art on the left/center
    bg = th.resize((w, h), Image.LANCZOS).filter(ImageFilter.GaussianBlur(28)).convert("RGBA")
    dark = Image.new("RGBA", (w, h), BLACK + (110,))
    bg.alpha_composite(dark)
    art = th.resize((int(h * 0.86 * th.width / th.height), int(h * 0.86)), Image.LANCZOS).convert("RGBA")
    # sticker frame
    frame = Image.new("RGBA", (art.width + 24, art.height + 24), WHITE + (255,))
    frame.alpha_composite(art, (12, 12))
    fr = frame.rotate(-2.5, expand=True, resample=Image.BICUBIC)
    sh = Image.new("RGBA", fr.size, (0, 0, 0, 0))
    sh.paste((0, 0, 0, 170), mask=fr.split()[3])
    bg.alpha_composite(sh.filter(ImageFilter.GaussianBlur(18)), (int((w - fr.width) / 2) + 14, int((h - fr.height) / 2) + 18))
    bg.alpha_composite(fr, (int((w - fr.width) / 2), int((h - fr.height) / 2)))
    scatter(bg, hash(name) % 1000, 30, 120)
    lk = lockup(54)
    bg.alpha_composite(lk, (w - lk.width - 30, h - lk.height - 20))
    bg.convert("RGB").save(OUT / f"{name}.png")


LAPA_POSES = {
    "wave": "06 26 2026.png",
    "grr": "06 06 2026.png",
    "timer": "photo_2026-09-05_20-58-48.jpg",
    "hoodie": "photo_2026-09-05_20-53-15.jpg",
    "sip": "photo_2026-09-05_20-49-40.jpg",
    "heart": "photo_2026-09-30_10-42-28.jpg",  # wallpaper only: the shirt text is too much for the installer/site
}


def cutout(src, max_side=1400):
    """Remove the white paper around line art and the handwritten captions."""
    import numpy as np
    from scipy import ndimage

    im = Image.open(src).convert("RGB")
    im.thumbnail((max_side, max_side), Image.LANCZOS)
    a = np.asarray(im).astype(np.int16)
    white = (a.min(axis=2) > 232)
    lab, _ = ndimage.label(white)
    h, w = white.shape
    # background = white regions touching top/left/right edges (figures are cut at the bottom)
    seeds = set(np.unique(lab[0, :])) | set(np.unique(lab[:, 0])) | set(np.unique(lab[:, -1]))
    seeds.discard(0)
    bg = np.isin(lab, list(seeds))
    fg = ~bg
    flab, n = ndimage.label(fg)
    if n:
        sizes = ndimage.sum(fg, flab, range(1, n + 1))
        keep = [i + 1 for i, s in enumerate(sizes) if s >= sizes.max() * 0.12]
        fg = np.isin(flab, keep)
    fg = ndimage.binary_fill_holes(fg)
    alpha = (fg * 255).astype(np.uint8)
    out = im.convert("RGBA")
    out.putalpha(Image.fromarray(alpha).filter(ImageFilter.GaussianBlur(0.7)))
    return out.crop(out.getbbox())


def sticker(img, border=14, ink=4):
    """White die-cut border + thin ink line + soft shadow, like a vinyl sticker."""
    a = img.split()[3]
    pad = border + ink + 30
    canvas = Image.new("RGBA", (img.width + pad * 2, img.height + pad * 2), (0, 0, 0, 0))
    big = Image.new("L", canvas.size, 0)
    big.paste(a, (pad, pad))
    white = big.filter(ImageFilter.MaxFilter(border * 2 + 1))
    inkm = white.filter(ImageFilter.MaxFilter(ink * 2 + 1))
    shadow = inkm.filter(ImageFilter.GaussianBlur(12))
    canvas.paste((0, 0, 0, 150), (8, 12), shadow)
    canvas.paste(BLACK + (255,), (0, 0), inkm)
    canvas.paste(WHITE + (255,), (0, 0), white)
    canvas.alpha_composite(img, (pad, pad))
    return canvas


def dalmatian_bg(w, h, seed=1):
    img = gradient(w, h, (44, 22, 34), (16, 10, 14)).convert("RGBA")
    rnd = random.Random(seed)
    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    for _ in range(int(w * h / 9000)):
        x, y = rnd.uniform(-40, w + 40), rnd.uniform(-40, h + 40)
        r = rnd.uniform(6, 34) * w / 1920
        d.ellipse([x - r, y - r * rnd.uniform(0.7, 1.1), x + r, y + r], fill=(255, 236, 236, rnd.randint(8, 20)))
    img.alpha_composite(layer.filter(ImageFilter.GaussianBlur(1.5)))
    scatter(img, seed + 40, 26, 55)
    return img


def lapa_assets():
    folder = ART / "lapa"
    seasonal = REPO / "profile/airootfs/usr/share/furros/lapa"
    mdir = OUT / "lapa"
    mdir.mkdir(exist_ok=True)
    for i, (pose, fname) in enumerate(LAPA_POSES.items()):
        src = folder / fname
        ny = seasonal / f"lapa-{pose}-ny.png"
        if pose != "grr" and ny.is_file():
            # These stickers already have their outline. Keep the existing wallpaper framing.
            st = Image.open(ny).convert("RGBA")
            cut_bottom = True
        elif src.exists():
            cut = cutout(src)
            st = sticker(cut)
            st.save(mdir / f"lapa-{pose}.png")
            cut_bottom = (cut.getchannel("A").crop((0, cut.height - 1, cut.width, cut.height)).histogram()[255]
                          > cut.width * 0.2)
        else:
            continue
        small = st.copy()
        small.thumbnail((520, 520), Image.LANCZOS)
        small.save(mdir / f"lapa-{pose}-small.png")
        # wallpaper: sticker on the right, FurrOS lockup on the left. Small sources are scaled up too;
        # art cut off at the bottom of the drawing sits lower so its straight edge stays off screen
        w, h = 1920, 1080
        bg = dalmatian_bg(w, h, seed=i + 3)
        k = min(w * 0.5 / st.width, h * (1.04 if cut_bottom else 0.92) / st.height)
        s = st.resize((round(st.width * k), round(st.height * k)), Image.LANCZOS)
        rot = s.rotate(-3 if i % 2 else 3, expand=True, resample=Image.BICUBIC)
        drop = int(h * (0.09 if cut_bottom else 0.0))
        bg.alpha_composite(rot, (w - rot.width - int(w * 0.04), h - rot.height + drop))
        lk = lockup(int(h * 0.11))
        bg.alpha_composite(lk, (int(w * 0.06), int(h * 0.36)))
        d = ImageDraw.Draw(bg)
        d.text((int(w * 0.075), int(h * 0.36) + lk.height + 10), "Лапа одобряет  •  Lapa approves",
               font=font(F_UI, 34), fill=CREAM, stroke_width=3, stroke_fill=BLACK)
        bg.convert("RGB").save(OUT / f"furros-lapa-{pose}.png")


def yuki_portrait():
    """Waist-up crop from the original transparent drawing, including both ears and the belt."""
    with Image.open(ART / "yuki" / "full.png") as original:
        return original.convert("RGBA").crop((570, 60, 1152, 924))


YUKI_LAYOUTS = {1920: (1, 1), 1728: (1, 1), 1440: (0.87, 0.8), 1350: (0.83, 0.71)}


def yuki_wallpapers(output, portrait, cut, w, logo_scale, caption_scale):
    """Recompose the original layers for each aspect ratio without cropping the sides."""
    h = 1080
    output.mkdir(parents=True, exist_ok=True)
    bg = dalmatian_bg(w, h, seed=25)
    k = (h * 0.94) / portrait.height
    layer = cut.resize((round(cut.width * k), round(cut.height * k)), Image.LANCZOS)
    left = w - layer.width + 2
    bg.alpha_composite(layer, (left, 60))
    lk = lockup(int(h * 0.11 * logo_scale))
    # Centre the visible lockup in the empty area to the left of the sticker.
    edge = left + layer.getchannel("A").getbbox()[0]
    paste_center(bg, lk.crop(lk.getbbox()), edge / 2, h / 2)
    bg.convert("RGB").save(output / "furros-yuki.png")
    excited_wallpaper(output / "furros-yuki-danyok.png", w, h, logo_scale, caption_scale)


def yuki_assets(output):
    """Use the original drawings for the desktop, login, welcome and boot menus."""
    portrait = yuki_portrait()
    cut = sticker(portrait, border=10, ink=3)
    for w, scales in YUKI_LAYOUTS.items():
        target = output if w == 1920 else output / f"{w}x1080"
        yuki_wallpapers(target, portrait, cut, w, *scales)

    (output / "avatars").mkdir(exist_ok=True)
    face = portrait.crop((104, 0, 536, 432))
    avatar = gradient(512, 512, (120, 28, 44), (38, 13, 27)).convert("RGBA")
    avatar.alpha_composite(sticker(face.resize((500, 500), Image.LANCZOS), border=7, ink=2), (-33, -16))
    avatar.convert("RGB").save(output / "avatars" / "furros-yuki.png")

    # Give the sticker the same 20px margin and height as the other upright boot sprites.
    scaled = portrait.resize((round(640 * portrait.width / portrait.height), 640), Image.LANCZOS)
    framed = sticker(scaled, border=10, ink=3)
    framed = framed.crop((23, 23, framed.width - 23, framed.height - 23))
    framed.save(output / "yuki-boot.png")
    framed.thumbnail((520, 520), Image.LANCZOS)
    framed.save(output / "yuki-small.png")


def excited_wallpaper(path, w=1920, h=1080, logo_scale=1, caption_scale=1):
    """Keep the artists' edge-to-edge framing, with the original sprites facing each other."""
    base = dalmatian_bg(w, h, seed=25)
    # The artists' transparent sheet, framed to match the supplied 2560×1440 reference.
    with Image.open(ART / "yuki" / "excited.png") as original:
        if original.mode != "RGBA" or original.size != (6061, 3445):
            raise ValueError("Expected the original transparent 6061×3445 character sheet")
        for character, box in (("yuki", (0, 0, 1884, 3445)), ("danyok", (4145, 123, 6061, 2855))):
            sprite = original.crop(box)
            if w == 1920:
                sprite.save(path.parent / f"excited-{character}.png")
            layer = sprite.resize((round(sprite.width * h / 2708), round(sprite.height * h / 2708)), Image.LANCZOS)
            x = round((box[0] - 592) * h / 2708)
            if character == "danyok":
                x += w - round(4814 * h / 2708)
            y = round((box[1] - 123) * h / 2708)
            cut = sticker(layer, border=10, ink=3)
            base.alpha_composite(cut, (x - (cut.width - layer.width) // 2, y - (cut.height - layer.height) // 2))
    lk = lockup(int(h * 0.11 * logo_scale))
    paste_center(base, lk.crop(lk.getbbox()), w / 2, h * 0.46)
    d = ImageDraw.Draw(base)
    d.text((w // 2, round(h * 0.59)), "Данёк немного взволнован  •  Danyok is excited",
           fill=CREAM, font=font(F_UI, round(h / 36 * caption_scale)), anchor="mm", stroke_width=3, stroke_fill=BLACK)
    base.convert("RGB").save(path)


def boot_sheet(path):
    """Reference sheet made only from the QOI assets embedded in FurrBoot."""
    assets = REPO / "bootloader/furrboot/assets"
    items = (
        ("yuki", "Юки"), ("lapa", "Лапа"), ("pixie_lying", "Пикси"), ("danyok", "Данёк"),
        ("danyok_sketch", "Данёк · скетч"), ("mimi", "Мими"), ("velvet", "Вельвет"),
        ("velvet-2", "Вельвет · 2"),
    )
    sheet = dalmatian_bg(1620, 1200, seed=25)
    draw = ImageDraw.Draw(sheet)
    with Image.open(assets / "logo.qoi") as logo:
        sheet.alpha_composite(logo.convert("RGBA"), (43, 29))
    draw.text((124, 56), "FurrBoot", font=font(F_TITLE, 50), anchor="lm", fill=CREAM)
    draw.text((1574, 60), "СПРАВОЧНИК СПРАЙТОВ", font=font(F_UI, 23), anchor="rm", fill=CYAN)
    for i, (name, title) in enumerate(items):
        x, y = 40 + (i % 4) * 390, 122 + (i // 4) * 527
        draw.rounded_rectangle((x + 5, y + 6, x + 372, y + 505), 26, fill=(11, 6, 9))
        draw.rounded_rectangle((x, y, x + 367, y + 499), 26, fill=(53, 32, 43), outline=(91, 52, 69), width=2)
        with Image.open(assets / (name + ".qoi")) as image:
            sprite = image.convert("RGBA")
            sprite = sprite.crop(sprite.getchannel("A").getbbox())
            sprite.thumbnail((328, 342), Image.LANCZOS)
            paste_center(sheet, sprite, x + 184, y + 207)
        draw.rounded_rectangle((x + 20, y + 17, x + 75, y + 58), 16, fill=CYAN)
        draw.text((x + 48, y + 35), str(i + 1), font=font(F_TITLE, 26), anchor="mm", fill=BLACK)
        draw.text((x + 184, y + 417), title, font=font(F_TITLE, 32), anchor="mm", fill=CREAM)
        key = name.replace("_lying", "").replace("_", "-")
        draw.text((x + 184, y + 462), key, font=font(F_UI, 22), anchor="mm", fill=PINK)
    path.parent.mkdir(parents=True, exist_ok=True)
    sheet.convert("RGB").save(path)


def yuki_announcement(path):
    """Render a separate announcement without changing the shipped backgrounds."""
    w, h = 1600, 1200
    bg = dalmatian_bg(w, h, seed=25)
    portrait = sticker(yuki_portrait(), border=10, ink=3)
    scale = 1110 / 864
    layer = portrait.resize((round(portrait.width * scale), round(portrait.height * scale)), Image.LANCZOS)
    bg.alpha_composite(layer, (w - layer.width - 6, 70))
    bg.alpha_composite(lockup(109), (65, 158))
    d = ImageDraw.Draw(bg)
    d.text((98, 436), "Знакомьтесь, Юки!", font=font(F_TITLE, 74),
           fill=WHITE, stroke_width=5, stroke_fill=BLACK)
    d.text((102, 547), "Новый маскот FurrOS", font=font(F_UI, 50),
           fill=CREAM, stroke_width=3, stroke_fill=BLACK)
    d.rounded_rectangle((101, 804, 345, 876), radius=16, fill=RED)
    d.text((223, 837), "1.0-beta5", font=font(F_TITLE, 42), fill=WHITE, anchor="mm")
    d.text((370, 838), "ОТКРЫТЫЙ БЕТА-ТЕСТ", font=font(F_UI, 38), fill=CREAM, anchor="lm")
    d.text((102, 903), "В новогоднюю ночь", font=font(F_UI, 46),
           fill=WHITE, stroke_width=3, stroke_fill=BLACK)
    bg.convert("RGB").save(path)


def new_year_card(path):
    """The project's boot logo over a pixel-art winter skyline for Beta 5."""
    w, h = 400, 300
    bg = gradient(w, h, (23, 15, 41), (117, 41, 66)).convert("RGBA")
    d = ImageDraw.Draw(bg)
    rnd = random.Random(2027)
    for _ in range(500):
        x, y = rnd.randrange(w), rnd.randrange(251)
        if 110 < x < 290 and 16 < y < 213:
            continue
        d.point((x, y), fill=rnd.choice([CREAM, (157, 90, 112), (203, 140, 153)]))
    for cx, cy, r, color in [(48, 62, 42, (255, 96, 93)), (350, 78, 40, (255, 180, 90)),
                             (304, 30, 18, (255, 126, 181)), (86, 134, 15, (255, 178, 86))]:
        for ray in range(18):
            angle = math.tau * ray / 18
            for i in range(3, 10):
                length = (i / 9) * r * (0.65 if ray % 2 else 1)
                x = cx + round(math.cos(angle) * length)
                y = cy + round(math.sin(angle) * length + (length / r)**2 * 7)
                if i < 7 or i == 9:
                    d.rectangle((x, y, x + int(i < 6), y + int(i < 6)), fill=CREAM if i == 3 else color)
    for x, y, size in [(104, 35, 3), (282, 64, 2), (54, 152, 3), (317, 136, 3),
                       (379, 17, 2), (24, 114, 2), (359, 176, 2), (127, 198, 2)]:
        d.line((x-size, y, x+size, y), CREAM)
        d.line((x, y-size, x, y+size), CREAM)

    for layer, color in enumerate([(82, 43, 76), (57, 34, 64), (35, 23, 44)]):
        for x in range(0, w + 5, 5):
            y = int(207 + layer*15 + 23*math.sin(math.pi*x/w) + 8*math.sin(x/44+layer))
            d.rectangle((x, y, x+4, h), fill=color)
            height = rnd.randint(6, 25)
            for k in range(3):
                tip = y - height + k*height//4
                width = (k+2)*height//10
                d.polygon([(x, tip), (x-width, tip+height//2), (x+width, tip+height//2)], fill=color)

    # Snow roofs, lamplight, and pines form a silhouette below the loading bar.
    for x, y in [(41, 231), (73, 236), (348, 229), (318, 237)]:
        d.rectangle((x-13, y-15, x+13, y+10), fill=BLACK)
        d.rectangle((x+6, y-26, x+9, y-14), fill=BLACK)
        d.polygon([(x-18, y-13), (x, y-27), (x+18, y-13)], fill=BLACK)
        d.line([(x-18, y-13), (x, y-27), (x+18, y-13)], (255, 205, 189), width=3)
        for k in (-8, 3):
            d.rectangle((x+k, y-10, x+k+4, y-5), fill=(255, 168, 72))
            d.line((x+k+2, y-10, x+k+2, y-5), BLACK)
    for x in range(w):
        y = int(231 + 9*math.sin(math.pi*x/w) + 2*math.sin(x/16))
        d.line((x, y, x, h), BLACK)
        d.line((x, y, x, y+1), (174, 117, 151))
    for x, size in [(6, 76), (20, 52), (106, 35), (299, 40), (374, 61), (394, 85)]:
        for i in range(4):
            y = 247-size + i*size//5
            width = (i+3)*size//18
            d.polygon([(x, y), (x-width, y+size*2//5), (x+width, y+size*2//5)], fill=BLACK)
            d.line((x-width, y+size*2//5, x, y), (175, 115, 145))

    digits = {"2": ("11110", "00001", "00001", "01110", "10000", "10000", "11111"),
              "0": ("01110", "10001", "10001", "10001", "10001", "10001", "01110"),
              "7": ("11111", "00001", "00010", "00100", "00100", "01000", "01000")}
    for dy, color in [(6, BLACK), (4, (177, 42, 59)), (2, RED), (0, CREAM)]:
        for i, digit in enumerate("2027"):
            for row, pattern in enumerate(digits[digit]):
                for col, cell in enumerate(pattern):
                    if cell == "1":
                        x, y = 108 + (6*i+col)*8, 91+row*8+dy
                        d.rectangle((x, y, x+7, y+7), fill=color)
    d.rectangle((113, 173, 286, 187), fill=BLACK, outline=CREAM, width=2)
    for i in range(24):
        x = 117+7*i
        d.rectangle((x, 177, x+4, 183), fill=(255, 80, 83))
    bg = bg.resize((1600, 1200), Image.Resampling.NEAREST)
    mark = lockup(94)
    paste_center(bg, mark.crop(mark.getbbox()), 800, 205)
    text = ImageDraw.Draw(bg)
    text.text((800, 827), "Новый год загружен!", font=font(F_TITLE, 58),
              fill=WHITE, stroke_width=5, stroke_fill=BLACK, anchor="mm")
    text.text((800, 1082), "1.0-beta5   •   ОТКРЫТЫЙ БЕТА-ТЕСТ", font=font(F_TITLE, 51),
              fill=CREAM, anchor="mm")
    bg.convert("RGB").save(path)


def syslinux_splash():
    w, h = 640, 480
    img = gradient(w, h, (40, 10, 22), BLACK).convert("RGBA")
    stripes(img, MAROON, 60, 40, 64)
    scatter(img, 5, 40, 40)
    lk = lockup(52)
    paste_center(img, lk, w / 2, 70)
    img.convert("RGB").save(OUT / "splash.png")


def plymouth():
    lg = logo(360)
    lg.save(OUT / "plymouth-logo.png")
    wm = wordmark(70)
    wm.save(OUT / "plymouth-wordmark.png")
    for i in range(8):
        im = Image.new("RGBA", (40, 40), (0, 0, 0, 0))
        paw(ImageDraw.Draw(im), 20, 22, 15, (PAW if i % 2 == 0 else RED) + (255,))
        im.save(OUT / f"plymouth-paw{i}.png")


def sddm_bg():
    wall_default(1920, 1080, "sddm-background")


def icons():
    lg = logo(512)
    lg.save(OUT / "furros-logo.png")
    for s in (16, 22, 24, 32, 48, 64, 128, 256):
        lg.resize((s, s), Image.LANCZOS).save(OUT / f"furros-logo-{s}.png")
    lockup(160).save(OUT / "furros-lockup.png")


if __name__ == "__main__":
    if len(sys.argv) > 1:
        import argparse

        parser = argparse.ArgumentParser(description=__doc__)
        mode = parser.add_mutually_exclusive_group(required=True)
        mode.add_argument("--yuki-announcement", type=Path, metavar="PNG")
        mode.add_argument("--new-year", type=Path, metavar="PNG")
        mode.add_argument("--boot-sheet", type=Path, metavar="PNG")
        mode.add_argument("--yuki", type=Path, metavar="OUTPUT")
        args = parser.parse_args()
        if args.yuki:
            yuki_assets(args.yuki)
        elif args.boot_sheet:
            boot_sheet(args.boot_sheet)
        elif args.new_year:
            new_year_card(args.new_year)
        else:
            yuki_announcement(args.yuki_announcement)
        sys.exit(0)

    icons()
    wall_default()
    wall_pink()
    lapa_assets()
    yuki_assets(OUT)
    # any extra art the user drops into art/taro becomes a wallpaper too
    for folder in ("taro",):
        files = sorted((ART / folder).glob("*.*")) if (ART / folder).exists() else []
        for i, p in enumerate(files):
            try:
                wall_from_thumb(p, f"furros-{folder}-{i + 1}")
            except Exception as e:  # noqa: BLE001
                print("skip", p, e, file=sys.stderr)
    syslinux_splash()
    plymouth()
    sddm_bg()
    print("ok", sorted(p.name for p in OUT.iterdir()))
