"""Bundle a local Reqman build without signing or publishing it."""

import argparse
import json
import plistlib
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profile", nargs="?", choices=("debug", "release"), default="release")
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=Path(tempfile.gettempdir()) / "reqman-dist",
        help="Destination directory (defaults to a temporary reqman-dist directory).",
    )
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("macOS packaging must run on macOS")

    root = Path(__file__).resolve().parent
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version", "1"],
        cwd=root,
        text=True,
    ))
    package = next(package for package in metadata["packages"] if package["name"] == "reqman")
    binary = Path(metadata["target_directory"]) / args.profile / "reqman"
    if not binary.is_file():
        command = "cargo build --locked" + (" --release" if args.profile == "release" else "")
        parser.error(f"Missing executable: {binary}. Run `{command}` first.")

    bundle = args.output_dir.expanduser().resolve() / "Reqman.app"
    (bundle / "Contents/MacOS").mkdir(parents=True, exist_ok=True)
    (bundle / "Contents/Resources").mkdir(exist_ok=True)
    shutil.copy2(binary, bundle / "Contents/MacOS/reqman")
    with (bundle / "Contents/Info.plist").open("wb") as stream:
        plistlib.dump({
            "CFBundleName": "Reqman",
            "CFBundleDisplayName": "Reqman",
            "CFBundleIdentifier": "io.github.hezhangjian.reqman",
            "CFBundleExecutable": "reqman",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": package["version"],
            "CFBundleVersion": "1",
            "LSMinimumSystemVersion": "15.0",
            "NSHighResolutionCapable": True,
        }, stream)
    print(bundle)


if __name__ == "__main__":
    main()
