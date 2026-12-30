"""Native offline release verification for a clean checkout. No install or publish."""
import argparse
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import zipfile


def run(*args, cwd=None):
    print("+", *args, flush=True)
    subprocess.run(args, cwd=cwd, check=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    opts = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    os.chdir(root)
    out = opts.out.resolve()
    if out.exists():
        raise FileExistsError(out)
    os.environ["CARGO_NET_OFFLINE"] = "true"
    os.environ["CARGO_TARGET_DIR"] = str(root/"target")
    os.environ["PYTHONDONTWRITEBYTECODE"] = "1"
    if subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=no"]):
        raise RuntimeError("Commit tracked changes first")
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    print(platform.platform(), platform.machine(), revision)
    run("rustc", "-Vv")
    run("cargo", "fmt", "--all", "--", "--check")
    run("cargo", "clippy", "--locked", "--all-targets", "--", "-D", "warnings")
    run("cargo", "test", "--locked")
    run("cargo", "test", "--locked", "--no-default-features", "--features", "glow")
    targets = [()] if sys.platform != "darwin" else [
        ("--target", cpu+"-apple-darwin") for cpu in ("aarch64", "x86_64")]
    for flags in targets:
        run("cargo", "build", "--release", "--locked", *flags)
    options = ["--msi"] if sys.platform == "win32" else []
    run(sys.executable, "-B", "packaging/bundle.py", out, *options)
    run(sys.executable, "-B", "packaging/verify.py", out, revision)
    source = next(out.glob("*-source.zip"))
    with tempfile.TemporaryDirectory(dir=root/"target") as temp:
        with zipfile.ZipFile(source) as archive:
            archive.extractall(temp)
        for flags in targets:
            run("cargo", "build", "--release", "--locked", "--offline", *flags,
                cwd=Path(temp)/source.name.removesuffix("-source.zip"))
    print("Native checks passed. Installation and desktop tests remain separate.")


if __name__ == "__main__":
    main()
