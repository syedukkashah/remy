"""Makes every form of the logo from logo.png. Needs Pillow. Run it after changing the logo."""

from pathlib import Path

from PIL import Image, ImageChops, ImageFilter

HERE = Path(__file__).parent
logo = Image.open(HERE / "logo.png").getchannel("A")


def square(mask, side, margin):
    """The mask in the middle of a square, with room around it."""
    mask = mask.crop(mask.getbbox())
    inner = side - 2 * margin
    scale = inner / max(mask.size)
    mask = mask.resize([max(1, round(length * scale)) for length in mask.size], Image.LANCZOS)
    result = Image.new("L", (side, side))
    result.paste(mask, [(side - length) // 2 for length in mask.size])
    return result


def icon(side):
    """Black with a light outline, to be visible on both dark and light taskbars."""
    zoom = 8 if side <= 64 else 2
    width = max(1.0, side / 40)
    shape = square(logo, side * zoom, round((width + 0.2) * zoom))
    outline = shape.filter(ImageFilter.GaussianBlur(width * zoom / 2))
    outline = outline.point(lambda value: min(255, max(0, (value - 12) * 12)))
    result = Image.new("RGBA", shape.size, (244, 244, 248, 0))
    result.putalpha(ImageChops.lighter(outline, shape))
    result.paste((12, 12, 16, 255), mask=shape)
    return result.resize((side, side), Image.LANCZOS)


sides = [16, 20, 24, 32, 40, 48, 64, 128, 256]
icons = [icon(side) for side in sides]
icons[-1].save(HERE / "remy.ico", sizes=[(side, side) for side in sides], append_images=icons[:-1])
icons[-1].save(HERE / "icon.png")
# For the window, which colors it to match the theme: how solid each pixel is, row by row.
(HERE / "logo-64.bin").write_bytes(square(logo, 64, 1).tobytes())
