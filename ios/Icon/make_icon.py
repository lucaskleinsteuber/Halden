#!/usr/bin/env python3
"""Makes Halden's app icon as an Icon Composer icon (`App/AppIcon.icon`).

    python3 ios/Icon/make_icon.py          # writes App/AppIcon.icon, Icon/preview.svg and Icon/mark.svg

The mark is a camera's aperture: six white blades on slate, the seams between them as wide as a
line, the opening in the middle free (docs/DESIGN.md › App icon). Always one flat colour.
"""

import json
import math
import pathlib
import shutil

SIZE = 1024
CENTER = SIZE / 2
HERE = pathlib.Path(__file__).resolve().parent
ICON = HERE.parent / "App" / "AppIcon.icon"

SLATE = "#1C262E"
MARK = "#FFFFFF"

OUTER = 292  # how far the blades reach: 57 % of the tile
OPENING = 100  # the opening in the middle (its corners)
SEAM = 18  # how wide the gap between two blades is


def point(radius, degrees):
    """A point at `radius` from the middle, `degrees` clockwise from straight up."""
    rad = math.radians(degrees)
    return (CENTER + radius * math.sin(rad), CENTER - radius * math.cos(rad))


def mark_svg():
    """The mark: a disc without its opening, cut by six seams. Each seam goes on where a side of
    the opening ends and lies on the inner side of that line, so it starts inside the opening and
    leaves clean corners. A mask cuts them, so the mark stays one shape of one colour."""
    hexagon = " L ".join(f"{x:.1f},{y:.1f}" for x, y in (point(OPENING, i * 60) for i in range(6)))
    seams = []
    for i in range(6):
        x, y = point(OPENING, i * 60)
        along = math.radians(i * 60 + 60)
        dx, dy = math.sin(along), -math.cos(along)
        corners = [(-OPENING / 2, 0), (OUTER * 1.2, 0), (OUTER * 1.2, SEAM), (-OPENING / 2, SEAM)]
        seam = " L ".join(f"{x + s * dx - w * dy:.1f},{y + s * dy + w * dx:.1f}" for s, w in corners)
        seams.append(f"M {seam} Z")
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {SIZE} {SIZE}" width="{SIZE}" height="{SIZE}">
  <defs>
    <mask id="blades" maskUnits="userSpaceOnUse" x="0" y="0" width="{SIZE}" height="{SIZE}">
      <rect width="{SIZE}" height="{SIZE}" fill="#FFFFFF"/>
      <path d="M {hexagon} Z" fill="#000000"/>
      <path d="{' '.join(seams)}" fill="#000000"/>
    </mask>
  </defs>
  <circle cx="{CENTER:.0f}" cy="{CENTER:.0f}" r="{OUTER}" fill="{MARK}" mask="url(#blades)"/>
</svg>
"""


def icon_json():
    red, green, blue = (int(SLATE[i : i + 2], 16) / 255 for i in (1, 3, 5))
    return {
        "fill": {"solid": f"srgb:{red:.5f},{green:.5f},{blue:.5f},1.00000"},
        "groups": [
            {
                "layers": [{"glass": False, "hidden": False, "image-name": "mark.svg", "name": "mark"}],
                "name": "Aperture",
                # Flat: whatever light the system adds is the system's.
                "shadow": {"kind": "none", "opacity": 0},
                "specular": False,
                "translucency": {"enabled": False, "value": 0},
            }
        ],
        "supported-platforms": {"circles": ["watchOS"], "squares": "shared"},
    }


def preview_svg():
    """The icon with its rounded tile, for the README and to look at without Xcode."""
    body = mark_svg().split(">", 1)[1].rsplit("</svg>", 1)[0]
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {SIZE} {SIZE}" width="{SIZE}" height="{SIZE}">
  <rect width="{SIZE}" height="{SIZE}" rx="230" fill="{SLATE}"/>{body}</svg>
"""


def main():
    if ICON.exists():
        shutil.rmtree(ICON)
    assets = ICON / "Assets"
    assets.mkdir(parents=True)
    (assets / "mark.svg").write_text(mark_svg())
    (ICON / "icon.json").write_text(json.dumps(icon_json(), indent=2) + "\n")
    (HERE / "mark.svg").write_text(mark_svg())
    (HERE / "preview.svg").write_text(preview_svg())
    print(f"wrote {ICON.relative_to(HERE.parent)}, Icon/preview.svg and Icon/mark.svg")


if __name__ == "__main__":
    main()
