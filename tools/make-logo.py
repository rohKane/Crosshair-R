# Draws the Crosshair R logo and every image made from it (needs Python with Pillow):
#   assets/logo.png, assets/logo-256.png  - README / repo
#   assets/logo-64.png                    - the window icon and the app's sidebar (build.rs)
#   assets/CrosshairR.ico                 - the exe's icon (build.rs embeds it)
#   Widget/Assets/*.png                   - the widget package's logos
#   Widget/Crosshair/Icons/*.png          - the Game Bar menu icon (no background)
# The images are committed, so building doesn't need this. Run: python tools/make-logo.py
import os
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BG = (22, 22, 26, 255)
ACCENT = (244, 106, 37, 255)  # rust orange, the app's accent
WHITE = (255, 255, 255, 255)
S = 1024  # drawn big, then scaled down smoothly


def font(px):
    for name in ("segoeuib.ttf", "arialbd.ttf"):
        try:
            return ImageFont.truetype(os.path.join(os.environ.get("WINDIR", "C:\\Windows"), "Fonts", name), px)
        except OSError:
            pass
    return ImageFont.load_default()


def mark(background=True, simple=False):
    """The logo at S x S. simple: thicker parts and no ring gaps, for tiny sizes."""
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    c = S // 2
    if background:
        d.rounded_rectangle((0, 0, S - 1, S - 1), radius=S * 22 // 100, fill=BG)
    # ring
    r = S * 0.34 if background else S * 0.40
    w = S * (0.075 if simple else 0.055)
    d.ellipse((c - r, c - r, c + r, c + r), outline=ACCENT, width=int(w))
    # ticks crossing the ring, pointing in
    t = S * (0.07 if simple else 0.055)
    out, inn = r + S * 0.09, r - S * 0.09
    for (dx, dy) in ((1, 0), (-1, 0), (0, 1), (0, -1)):
        if dx:
            x0, x1 = sorted((c + dx * inn, c + dx * out))
            d.rectangle((x0, c - t / 2, x1, c + t / 2), fill=ACCENT)
        else:
            y0, y1 = sorted((c + dy * inn, c + dy * out))
            d.rectangle((c - t / 2, y0, c + t / 2, y1), fill=ACCENT)
    # the R
    f = font(int(S * (0.46 if background else 0.52)))
    box = d.textbbox((0, 0), "R", font=f)
    tw, th = box[2] - box[0], box[3] - box[1]
    d.text((c - tw / 2 - box[0], c - th / 2 - box[1]), "R", font=f, fill=WHITE)
    return img


def save(img, size, path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    img.resize(size, Image.LANCZOS).save(path)


def on_canvas(w, h, scale):
    """The logo centered on a dark w x h canvas (wide tiles, splash screen)."""
    canvas = Image.new("RGBA", (w, h), BG)
    n = int(min(w, h) * scale)
    canvas.alpha_composite(mark(background=False).resize((n, n), Image.LANCZOS), ((w - n) // 2, (h - n) // 2))
    return canvas


full, small, bare = mark(), mark(simple=True), mark(background=False)
save(full, (512, 512), os.path.join(ROOT, "assets", "logo.png"))
save(full, (256, 256), os.path.join(ROOT, "assets", "logo-256.png"))
save(full, (64, 64), os.path.join(ROOT, "assets", "logo-64.png"))  # the window and sidebar (build.rs)
sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
frames = [(small if n <= 32 else full).resize((n, n), Image.LANCZOS) for n in sizes]
frames[-1].save(os.path.join(ROOT, "assets", "CrosshairR.ico"), sizes=[(n, n) for n in sizes], append_images=frames[:-1])

wa = os.path.join(ROOT, "Widget", "Assets")
save(full, (150, 150), os.path.join(wa, "Square150x150Logo.png"))
save(small, (44, 44), os.path.join(wa, "Square44x44Logo.png"))
save(full, (50, 50), os.path.join(wa, "StoreLogo.png"))
on_canvas(310, 150, 0.8).save(os.path.join(wa, "Wide310x150Logo.png"))
on_canvas(620, 300, 0.6).save(os.path.join(wa, "SplashScreen.png"))
icons = os.path.join(ROOT, "Widget", "Crosshair", "Icons")
bare_small = mark(background=False, simple=True)
for n in (16, 20, 24, 32, 44, 256):
    save(bare_small if n <= 32 else bare, (n, n), os.path.join(icons, f"icon.targetsize-{n}.png"))
print("Logo images written.")
