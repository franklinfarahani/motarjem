"""Build Motarjem for Windows x64. Model and tool downloads belong to the app."""
from pathlib import Path
import argparse
import os
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent


def package():
    dest = ROOT / "dist/Motarjem"
    if (dest / "models").exists() or (dest / "tools").exists():
        raise SystemExit("Move the previous full bundle out of dist/Motarjem before packaging.")
    dest.mkdir(parents=True, exist_ok=True)
    # Windows locks the running executable. Try it before updating companion files.
    binary = ROOT / "target/release/motarjem.exe"
    try:
        shutil.copy2(binary, dest / "Motarjem.exe")
    except PermissionError as exc:
        if getattr(exc, "winerror", None) != 32:
            raise
        dest = Path(tempfile.mkdtemp(prefix="Motarjem-", dir=dest.parent))
        print("Motarjem.exe is in use. Packaging a separate copy.", file=sys.stderr)
        shutil.copy2(binary, dest / "Motarjem.exe")
    shutil.copy2("assets/OFL.txt", dest)
    shutil.copy2("assets/Inter-OFL.txt", dest)
    shutil.copy2("README.md", dest)
    print(dest / "Motarjem.exe")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package", action="store_true", help="Copy the release into dist/Motarjem")
    args = parser.parse_args()
    if sys.platform != "win32":
        raise SystemExit("Build on Windows x64.")
    os.chdir(ROOT)
    subprocess.run(["cargo", "build", "--release", "--locked"], check=True)
    if args.package:
        package()
