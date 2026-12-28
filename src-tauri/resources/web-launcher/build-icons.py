#!/usr/bin/env python3
"""Tạo icon cho file mở web trên Desktop, mỗi sản phẩm một bộ .svg, .ico, .icns.

Chạy từ thư mục gốc dự án, sau `npm install`:
    python3 src-tauri/resources/web-launcher/build-icons.py

Cỡ 32px trở xuống trên Windows dùng bản vẽ riêng (biểu tượng to hơn, bỏ ba chấm)
vì thu nhỏ bản lớn thì không nhìn ra. Bản Mac chừa lề theo khuôn icon của macOS.
"""

import shutil
import struct
import subprocess
import tempfile
from pathlib import Path

OUT = Path(__file__).resolve().parent
ROOT = OUT.parents[2]

# Vẽ lại từ icon ứng dụng của từng sản phẩm. bar: màu thanh trên cùng;
# box: tâm x, tâm y, chiều rộng của biểu tượng.
PRODUCTS = {
    "vaone": {
        "bar": ("#e30d14", "#ff6a1a"),
        "box": (512, 512, 615),
        "mark": """<g fill="url(#red)">
      <path d="M205 313C232 301 255 297 280 297C328 297 368 320 390 360L552 644C563 664 580 673 604 667L582 704C566 731 545 751 516 751C488 751 467 735 452 710L262 386C247 357 229 333 205 313Z"/>
      <path d="M756 273C772 297 774 322 765 346L621 637C594 644 571 625 571 600C571 594 573 590 575 586L695 356L645 372L662 319Z"/>
    </g>
    <g fill="url(#orange)">
      <path d="M615 340C604 372 610 408 629 435L557 574L494 459C480 431 489 405 516 389Z"/>
      <path d="M756 273L820 386L747 522L715 446L765 346C774 322 772 297 756 273Z"/>
    </g>""",
    },
    "vashop": {
        "bar": ("#c20008", "#c20008"),
        "box": (481, 524, 545),
        "mark": """<path d="M229 377H300L436 626H667L734 508" fill="none" stroke="#c20008" stroke-width="40" stroke-linecap="round" stroke-linejoin="round"/>
    <g fill="#c20008">
      <circle cx="489" cy="702" r="45.5"/>
      <circle cx="628" cy="702" r="45.5"/>
      <path d="M434 328L532 354C541 357 543 364 538 372L493 443C487 453 475 453 469 443L418 352C409 337 419 324 434 328Z"/>
      <path d="M610 340C612 336 615 333 620 331L693 301C706 297 714 308 708 320L574 550C564 568 541 567 531 550L510 513C507 508 507 504 510 499Z"/>
    </g>""",
    },
    # Logo VACOM, dùng cho các sản phẩm còn lại.
    "vacom": {
        "bar": ("#d71f26", "#d71f26"),
        "box": (256, 256, 492),
        "mark": """<g fill="#d71f26">
      <path d="M10 62C28 49 50 45 74 45C112 45 138 63 159 99L324 386C332 398 342 402 358 398C349 421 338 441 322 456C296 479 262 470 238 432Z"/>
      <path d="M236 170C228 156 231 144 244 135C270 117 303 105 332 82C325 97 327 110 335 124L402 239C420 270 419 297 401 324C393 337 384 350 374 363C366 373 356 372 349 361Z"/>
      <path d="M353 105C347 94 349 86 359 78C374 66 390 55 407 45C424 35 438 39 448 55L498 139C503 148 503 154 498 163L444 255Z"/>
    </g>""",
    },
}

DOTS = """  <g fill="#fff">
    <circle cx="252" cy="200" r="29"/>
    <circle cx="344" cy="200" r="29" opacity=".75"/>
    <circle cx="436" cy="200" r="29" opacity=".5"/>
  </g>
"""


def svg(product, view_box, small=False):
    left, right = product["bar"]
    x, y, width = product["box"]
    bar, center, target = (246, 586, 690) if small else (296, 612, 540)
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view_box}">
  <defs>
    <linearGradient id="bar"><stop offset="0" stop-color="{left}"/><stop offset="1" stop-color="{right}"/></linearGradient>
    <linearGradient id="page" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="#f1f2f5"/></linearGradient>
    <linearGradient id="red" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#f5141b"/><stop offset="1" stop-color="#cb0000"/></linearGradient>
    <linearGradient id="orange" x1="0" y1="0" x2="0" y2="1"><stop offset=".3" stop-color="#ff6315"/><stop offset="1" stop-color="#d9303a"/></linearGradient>
    <clipPath id="tile"><rect x="100" y="100" width="824" height="824" rx="185"/></clipPath>
  </defs>
  <g clip-path="url(#tile)">
    <path d="M100 100H924V924H100Z" fill="url(#page)"/>
    <path d="M100 100H924V{bar}H100Z" fill="url(#bar)"/>
  </g>
{"" if small else DOTS}  <rect x="104" y="104" width="816" height="816" rx="181" fill="none" stroke="#5a0a0e" stroke-opacity=".25" stroke-width="8"/>
  <g transform="translate(512 {center}) scale({target / width:.4f}) translate({-x} {-y})">
    {product["mark"]}
  </g>
</svg>
"""


def tauri_icon(source, out):
    tauri = ROOT / "node_modules/.bin/tauri"
    subprocess.run([tauri, "icon", source, "-o", out], cwd=ROOT, check=True, capture_output=True)


def read_ico(path):
    data = path.read_bytes()
    images = {}
    for i in range(struct.unpack_from("<H", data, 4)[0]):
        *head, size, offset = struct.unpack_from("<BBBBHHII", data, 6 + 16 * i)
        images[head[0] or 256] = (head, data[offset : offset + size])
    return images


def write_ico(path, images):
    offset = 6 + 16 * len(images)
    header, body = struct.pack("<HHH", 0, 1, len(images)), b""
    for _, (head, data) in sorted(images.items()):
        header += struct.pack("<BBBBHHII", *head, len(data), offset + len(body))
        body += data
    path.write_bytes(header + body)


for name, product in PRODUCTS.items():
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        variants = {
            "large": svg(product, "88 88 848 848"),
            "small": svg(product, "92 92 840 840", small=True),
            "mac": svg(product, "0 0 1024 1024"),
        }
        for variant, content in variants.items():
            (tmp / f"{variant}.svg").write_text(content)
            tauri_icon(tmp / f"{variant}.svg", tmp / variant)
        images = read_ico(tmp / "large/icon.ico")
        images.update((s, i) for s, i in read_ico(tmp / "small/icon.ico").items() if s <= 32)
        write_ico(OUT / f"{name}.ico", images)
        shutil.copyfile(tmp / "mac/icon.icns", OUT / f"{name}.icns")
        (OUT / f"{name}.svg").write_text(variants["large"])
    print(name)
