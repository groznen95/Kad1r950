#!/usr/bin/env python3
"""ru.html and the Russian simulator's wasm as one page that opens straight from a disk.

    cargo simweb --features ru && python3 sim-web/mkru.py OUT.html
"""
import base64
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
WASM = os.path.join(os.environ.get("CARGO_TARGET_DIR", os.path.join(HERE, "..", "target")), "wasm32-unknown-unknown/wasm/ferrite_sim_web.wasm")

page = open(os.path.join(HERE, "ru.html"), encoding="utf-8").read()
wasm = base64.b64encode(open(WASM, "rb").read()).decode()
assert page.count("<script>") == 1
open(sys.argv[1], "w", encoding="utf-8").write(page.replace("<script>", f'<script type="text/plain" id="wasm">{wasm}</script>\n<script>'))
print(sys.argv[1], os.path.getsize(sys.argv[1]), "bytes")
