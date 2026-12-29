"""エンジンをWASMにビルドして web/engine.wasm に置く。使い方: python engine/build_web.py"""
import os
import shutil
import subprocess
from pathlib import Path

here = Path(__file__).resolve().parent
cargo = shutil.which("cargo") or str(Path.home() / ".cargo/bin/cargo")
target = here / "target/w"
subprocess.run(
    [cargo, "rustc", "--release", "--lib", "--crate-type", "cdylib", "--target", "wasm32-unknown-unknown", "--", "-C", "strip=symbols"],
    cwd=here,
    env={**os.environ, "CARGO_TARGET_DIR": str(target)},
    check=True,
)
out = here.parent / "web/engine.wasm"
out.parent.mkdir(exist_ok=True)
shutil.copyfile(target / "wasm32-unknown-unknown/release/chess_engine.wasm", out)
print(f"{out.name}: {out.stat().st_size / 1024:.0f}KB")
