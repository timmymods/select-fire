#!/usr/bin/env python3
"""Generate pre-sized UI textures from the six checked-in original designs."""
from pathlib import Path
import sys

try:
    from PIL import Image
except ImportError:
    sys.exit('Building Select Fire requires Python 3 and Pillow (python3-pil).')

assets = Path(sys.argv[1])
out = Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
variants = ('hud_auto', 'hud_semi', 'hud_burst', 'wheel_auto', 'wheel_semi', 'wheel_burst')
sizes = (16, 18, 19, 24, 27, 28, 36, 37, 48, 54, 56, 64, 80, 96, 128)
lines = [f'pub const SIZES: &[usize] = &{list(sizes)!r};',
         'pub static SIZED_ICONS: [&[&[u8]]; 6] = [']
for name in variants:
    original = Image.open(assets / f'{name}.png').convert('RGBA')
    lines.append('    &[')
    for size in sizes:
        filename = f'{name}_{size}.png'
        original.resize((size, size), Image.Resampling.LANCZOS).save(out / filename)
        lines.append(f'        include_bytes!(concat!(env!("OUT_DIR"), "/{filename}")),')
    lines.append('    ],')
lines.append('];')
(out / 'sized_icons.rs').write_text('\n'.join(lines) + '\n', encoding='utf-8')
