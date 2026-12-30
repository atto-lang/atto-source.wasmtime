from pathlib import Path
import subprocess
import sys
import tempfile
import wasmtime

here = Path(__file__).resolve().parent
with tempfile.TemporaryDirectory() as t:
    artifact = Path(t) / "startup.wasm"
    artifact.write_bytes(wasmtime.wat2wasm((here / "startup.wat").read_text()))
    out = subprocess.check_output([sys.executable, here / "run.py", artifact], timeout=20)
    if out != b"4249":
        raise RuntimeError("independent startup snapshots failed")
