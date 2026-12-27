"""Check public release inputs. Optionally export reviewed sources without Git history."""
import argparse
from pathlib import Path
import re
import subprocess
import zipfile

PRESETS = ["Frutiger Aero", "White", "Mirage", "Fjord", "Orbit", "Carbon",
           "Merlot", "Blueprint", "Matcha"]
FILES = set("""
.github/workflows/release.yml .gitignore Cargo.lock Cargo.toml LICENSE README.md build.rs
assets/4.png assets/Aero.gif assets/Fjord.gif assets/Glass.gif assets/Mirage.gif
assets/Orbit.gif assets/icons/app.ico assets/icons/app.png
docs/INSTALL.md docs/LINUX.md docs/RELEASING.md src/default-theme.json src/es.txt
tools/check_release.py tools/heart.js tools/heart_pause.js tools/linux_heart.py
tools/linux_signin.py tools/make_logo.py tools/package_linux.py tools/player888.spec
tools/render_aero.py tools/render_glass.py tools/render_loops.py tools/session_stream.py
tools/stream_worker.py
""".split())
SECRET = re.compile(
    rb"(?i)(?:[A-Z]:[\\/]+Users[\\/]+[^\\/\s]+|/home/[\w.-]+/|"
    rb"[\w.+-]+@(?:gmail|hotmail|outlook|yahoo)\.com|"
    rb"(?:SAPISID|__Secure-3PSID|SID)=[a-z0-9._/-]{20,}|"
    rb"ya29\.[\w.-]{20,}|gh[pousr]_[\w]{28,}|github_pat_[\w]{30,}|"
    rb"-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----)"
)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--export", type=Path, help="New source ZIP outside the repository")
    args = parser.parse_args()
    names = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"]
    ).decode().split("\0")
    files = {}
    for name in sorted(set(names) - {""}):
        path = Path(name)
        if name not in FILES and not re.fullmatch(
            r"src/(?:lastfm/)?[a-z_]+\.rs|docs/releases/v\d+\.\d+\.\d+\.md", name
        ):
            raise SystemExit(f"Review unexpected file: {name}")
        if path.is_symlink() or not path.resolve().is_relative_to(Path.cwd()):
            raise SystemExit(f"External file: {name}")
        data = path.read_bytes()
        if SECRET.search(data):
            raise SystemExit(f"Possible personal data in {name}")
        files[name] = data
    if FILES - files.keys():
        raise SystemExit(f"Missing files: {FILES - files.keys()}")
    names = re.findall(r'^\s*name: "([^"]+)",', files["src/presets.rs"].decode(), re.M)
    if names != PRESETS:
        raise SystemExit("Review bundled theme collection")
    print(f"Checked {len(files)} source files and {len(names)} presets")
    if args.export:
        if args.export.resolve().is_relative_to(Path.cwd()):
            raise SystemExit("Export outside the project")
        with zipfile.ZipFile(args.export, "x", zipfile.ZIP_DEFLATED) as archive:
            for name, data in files.items():
                archive.writestr(name, data)


if __name__ == "__main__":
    main()
