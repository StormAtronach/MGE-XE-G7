"""Makes AppIcon.ico and WindowIcon.png from the drawing of Numidium in the game's book
"Divine Metaphysics" (page 3, 750 x 750 pixels). Needs numpy and opencv-python.

    python make_icon.py <the picture of the page>

The lines are those of the drawing. The script removes the notes around the figure and puts a
thin wash behind it. Small sizes get a closer crop, heavier cables and a darker wash, because
the lines are too fine there. All the points below are in pixels of the page.
"""

import struct
import sys
from pathlib import Path

import cv2
import numpy as np

SCALE = 4  # the work is done at this multiple of the page's size
PAPER, WASH, INK = (np.float32(c) for c in ([166, 222, 232], [92, 138, 166], [14, 22, 32]))  # BGR
SIZES = (16, 20, 24, 32, 40, 48, 64, 96, 128, 256)
WINDOW_SIZE = 48  # Windows shrinks this one for the title bar

BUST = (214, 0, 604, 390)
HEAD_AND_SHOULDER = (240, 14, 576, 350)

# The figure, without the notes and their pointer lines.
FIGURE = [
    (284, 20), (300, 20), (318, 26), (372, 18), (440, 8), (486, 48), (492, 150), (506, 185), (500, 226),
    (560, 248), (600, 330), (672, 420), (672, 470), (600, 500), (520, 470), (500, 520), (500, 760),
    (200, 760), (262, 560), (262, 470), (180, 540), (172, 470), (215, 370), (222, 340), (240, 290),
    (262, 240), (292, 170), (318, 148), (300, 100), (280, 84),
]  # fmt: skip
BODY = [
    (300, 176), (303, 222), (276, 250), (236, 304), (229, 356), (231, 372), (520, 384), (598, 360),
    (590, 320), (560, 262), (500, 234), (484, 232), (500, 190), (478, 176), (462, 166), (484, 144),
    (484, 100), (472, 84), (472, 60), (452, 49), (436, 54), (402, 98), (384, 72), (368, 78), (345, 86),
    (338, 108), (337, 140), (328, 160),
]  # fmt: skip
BELOW_THE_CHEST = [(229, 356), (200, 420), (200, 480), (640, 480), (640, 420), (598, 356)]
# Below 40 pixels these gaps keep the head, the fan and the shoulder apart.
GAPS = [
    [(384, 30), (412, 30), (404, 98), (418, 128), (414, 172), (392, 172), (390, 110)],
    [(462, 150), (520, 150), (520, 176), (462, 170)],
    [(484, 196), (520, 196), (520, 232), (478, 226)],
]
FAN = [(400, 98), (438, 54), (452, 46), (476, 58), (490, 140), (428, 150)]


def fill(mask, points, value=255):
    cv2.fillPoly(mask, [np.int32(np.array(points) * SCALE)], value)


def heavier(mask, pixels):
    radius = round(pixels * SCALE)
    return cv2.dilate(mask, cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (2 * radius + 1,) * 2)) if radius else mask


def shrink(mask, crop, size):
    x0, y0, x1, y1 = (v * SCALE for v in crop)
    return cv2.resize(np.float32(mask[y0:y1, x0:x1]), (size, size), interpolation=cv2.INTER_AREA)[..., None]


class Drawing:
    def __init__(self, page):
        grey = cv2.cvtColor(page, cv2.COLOR_BGR2GRAY)
        large = cv2.resize(grey, None, fx=SCALE, fy=SCALE, interpolation=cv2.INTER_CUBIC)
        self.ink = np.uint8(cv2.GaussianBlur(large, (0, 0), 2.2) < 118) * 255
        figure = np.zeros_like(self.ink)
        fill(figure, FIGURE)
        self.ink &= figure
        count, labels, stats, _ = cv2.connectedComponentsWithStats(self.ink)
        specks = [i for i in range(1, count) if stats[i, 4] < SCALE * SCALE * 9]
        self.ink[np.isin(labels, specks)] = 0

        self.body = np.zeros_like(self.ink)
        fill(self.body, BODY)
        self.body = cv2.dilate(self.body, np.ones((9, 9), np.uint8))
        fill(self.body, BELOW_THE_CHEST)
        self.small_body = self.body.copy()
        for gap in GAPS:
            fill(self.small_body, gap, 0)
        fill(self.small_body, FAN)

        # The cables above the head, and the one at the left of the fan.
        self.cables = self.ink.copy()
        self.cables[170 * SCALE :] = 0
        self.cables[100 * SCALE :, 396 * SCALE :] = 0

        grain = np.random.default_rng(3).normal(0, 1, page.shape[:2]).astype(np.float32)
        grain = cv2.GaussianBlur(grain, (0, 0), 6)
        self.grain = cv2.resize(grain / grain.std() * 3, None, fx=SCALE, fy=SCALE)

    def icon(self, size):
        # The crop, how much heavier the ink and the cables are, the wash, and the ink's strength.
        crop, ink_weight, cable_weight, wash, strength = (
            (BUST, 0, 0, 0.30, 1) if size >= 128
            else (BUST, 0.4, 0.6, 0.42, 1) if size >= 64
            else (HEAD_AND_SHOULDER, 0.2, 1.6, 0.62, 1) if size >= 40
            else (HEAD_AND_SHOULDER, 0, 2.6, 0.85, 0.9) if size >= 24
            else (HEAD_AND_SHOULDER, 0, 3.4, 1, 0.35)
        )  # fmt: skip
        body = self.body if size >= 40 else self.small_body
        ink = heavier(self.ink, ink_weight) if size >= 24 else self.ink & self.small_body
        dark = INK * 0.45 + WASH * 0.55
        grain = shrink(self.grain, crop, size)

        colour = PAPER + grain
        amount = shrink(cv2.GaussianBlur(body, (0, 0), 3), crop, size) / 255 * wash
        colour = colour * (1 - amount) + ((WASH if size >= 24 else dark) + grain * 1.5) * amount
        if cable_weight:
            amount = shrink(heavier(self.cables, cable_weight), crop, size) / 255
            colour = colour * (1 - amount) + (INK if size >= 40 else dark * 0.8) * amount
        amount = np.clip(shrink(ink, crop, size) / 255 * 1.15, 0, 1) * strength
        colour = colour * (1 - amount) + INK * amount
        return np.dstack([colour, np.full((size, size, 1), 255.0)]).clip(0, 255).astype(np.uint8)


def ico(pictures):
    """The .ico file of the pictures: a PNG for 256 pixels, bitmaps for the rest."""
    blobs = []
    for picture in pictures:
        size = picture.shape[0]
        if size == 256:
            blobs.append(cv2.imencode(".png", picture)[1].tobytes())
            continue
        mask = bytes((size + 31) // 32 * 4 * size)
        header = struct.pack("<IiiHHIIiiII", 40, size, 2 * size, 1, 32, 0, size * size * 4 + len(mask), 0, 0, 0, 0)
        blobs.append(header + picture[::-1].tobytes() + mask)
    offset = 6 + 16 * len(pictures)
    table = struct.pack("<HHH", 0, 1, len(pictures))
    for picture, blob in zip(pictures, blobs):
        size = picture.shape[0] % 256
        table += struct.pack("<BBBBHHII", size, size, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
    return table + b"".join(blobs)


def main():
    page = cv2.imread(sys.argv[1])
    if page is None or page.shape[:2] != (750, 750):
        sys.exit("The picture of the page must have 750 x 750 pixels.")
    drawing, folder = Drawing(page), Path(__file__).parent
    (folder / "AppIcon.ico").write_bytes(ico([drawing.icon(size) for size in SIZES]))
    cv2.imwrite(str(folder / "WindowIcon.png"), drawing.icon(WINDOW_SIZE))


if __name__ == "__main__":
    main()
