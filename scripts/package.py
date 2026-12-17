"""Package existing release binaries. Does not build anything or upload files."""
from pathlib import Path
import hashlib
import zipfile
import sys
import re

root = Path(__file__).resolve().parents[1]
version = re.search(r'^version = "(.*?)"$', (root / 'Cargo.toml').read_text(), re.M)[1]
dist = root / "dist"
dist.mkdir(exist_ok=True)
targets = {
    "macos-arm64": ("aarch64-apple-darwin", "spirelens", "SpireLens.command"),
    "macos-x64": ("x86_64-apple-darwin", "spirelens", "SpireLens.command"),
    "windows-x64": ("x86_64-pc-windows-gnullvm", "spirelens.exe", "SpireLens.exe"),
    "linux-x64": ("x86_64-unknown-linux-gnu", "spirelens", "spirelens")
}
checksums = []
for name in sys.argv[1:] or targets:
    triple, filename, dest = targets[name]
    binary = root / "target" / triple / "release" / filename
    if not binary.is_file():
        import platform
        system = {"Darwin":"macos", "Windows":"windows", "Linux":"linux"}.get(platform.system())
        arch = {"x86_64":"x64", "amd64":"x64", "aarch64":"arm64", "arm64":"arm64"}.get(platform.machine().lower())
        if f"{system}-{arch}" != name:
            raise SystemExit(f"Missing {binary}")
        binary = root / "target/release" / filename
    output = dist / f"SpireLens-{version}-{name}.zip"
    with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED) as z:
        z.write(binary, dest)
        z.write(root / "README.md", "README.md")
        z.write(root / "LICENSE", "LICENSE")
        z.write(root / "THIRD_PARTY_NOTICES.md", "THIRD_PARTY_NOTICES.md")
        for path in sorted((root / "examples").glob("*.json")):
            z.write(path, "examples/" + path.name)
        z.write(root / "docs/verification.md", "docs/verification.md")
        z.write(root / "docs/query.md", "docs/query.md")
        z.write(root / "docs/development.md", "docs/development.md")
        z.write(root / "docs/preview.png", "docs/preview.png")
        z.write(root / "docs/merchant.png", "docs/merchant.png")
        z.write(root / "docs/route.png", "docs/route.png")
        z.write(root / "docs/100-rooms-v12.json", "docs/100-rooms-v12.json")
        for doc in ["serve.md", "performance.md", "load-results.json", "100-rooms.md", "100-rooms.json"]:
            z.write(root / "docs" / doc, "docs/" + doc)
        z.write(root / "deploy/nginx.conf.example", "deploy/nginx.conf.example")
    with zipfile.ZipFile(output) as z:
        assert z.testzip() is None and z.read(dest) == binary.read_bytes()
        if name.startswith("macos"):
            assert z.getinfo(dest).external_attr >> 16 & 0o111
    digest = hashlib.sha256(output.read_bytes()).hexdigest()
    checksums.append(f"{digest}  {output.name}\n")
    print(output.name, output.stat().st_size, digest)
(dist / "SHA256SUMS").write_text("".join(checksums), encoding="ascii")
