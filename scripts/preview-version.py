"""Steam preview metadata and optional read-only CLI assembly comparison."""
import argparse
import hashlib
import platform
import json
import os
import re
from pathlib import Path


def read(path):
    try:
        if path.is_file() and path.stat().st_size <= 524288:
            return path.read_text(encoding="utf-8-sig")
    except (OSError, UnicodeError):
        pass
    return ""


def version(game):
    for rel in ["release_info.json", "SlayTheSpire2.app/Contents/Resources/release_info.json",
                "Contents/Resources/release_info.json"]:
        try:
            info = json.loads(read(game / rel))
            match = re.fullmatch(r"v?(\d+\.\d+\.\d+)", info["version"])
        except (KeyError, ValueError, TypeError):
            continue
        if match:
            return match.group(1)
    return None


def detect():
    if os.getenv("STS2_DIR"):
        return version(Path(os.environ["STS2_DIR"])), None, Path(os.environ["STS2_DIR"])
    default = {
        "Darwin": Path.home() / "Library/Application Support/Steam",
        "Windows": Path(os.getenv("ProgramFiles(x86)", "C:/Program Files (x86)")) / "Steam",
        "Linux": Path.home() / ".local/share/Steam",
    }.get(platform.system())
    if default is None and not os.getenv("STEAM_DIR"):
        return None, None, None
    steam = Path(os.getenv("STEAM_DIR", default))
    folders = read(steam / "steamapps/libraryfolders.vdf")
    paths = re.findall(r'(?im)^\s*"path"\s*"([^"]+)"', folders)
    for path in [steam, *(Path(x.replace("\\\\", "\\")) for x in paths)]:
        if not path.is_absolute():
            continue
        apps = path / "steamapps"
        manifest = read(apps / "appmanifest_2868840.acf")
        if not re.search(r'(?im)^\s*"appid"\s*"2868840"', manifest):
            continue
        game = apps / "common/Slay the Spire 2"
        num = version(game)
        if num:
            build = re.search(r'(?im)^\s*"buildid"\s*"(\d{1,20})"', manifest)
            return num, build[1] if build else None, game
    return None, None, None


def digest(assembly):
    h = hashlib.sha256()
    with assembly.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def compare_cli(cli, game, number, build_id):
    if game is None or not number:
        raise SystemExit("未找到游戏版本文件，可将 STS2_DIR 指向安装目录。")
    ref = cli / "lib/sts2.dll"
    roots = [game, game / "SlayTheSpire2.app/Contents/Resources", game / "Contents/Resources"]
    files = [p for root in roots for p in [root / "sts2.dll", *root.glob("data_sts2_*/sts2.dll")]
             if p.is_file()]
    if not ref.is_file() or not files:
        raise SystemExit("未找到 CLI 或游戏的程序集。")
    cli_hash = digest(ref)
    installed = sorted({digest(f) for f in files})
    matches = cli_hash in installed
    print(json.dumps({"version": number, "build": build_id, "identical": matches,
                      "cli_sha256": cli_hash, "installed_sha256": installed}, indent=2))
    if not matches:
        raise SystemExit("CLI 和已安装游戏的程序集不同。请分开记录两者的测试结果。")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-cli", type=Path, help="Compare lib/sts2.dll in the given directory with the game")
    args = parser.parse_args()
    number, build_id, game = detect()
    if args.check_cli:
        compare_cli(args.check_cli, game, number, build_id)
    elif number:
        print("#game=" + number + ("&build=" + build_id if build_id else ""))
