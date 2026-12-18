"""Build Radverk's two managed entry points and render the pinned tap formula."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
HELPERS = ("radverk-sql.dll", "radverk-bacpac.dll")


def build_helpers(folder):
    assemblies = []
    for filename in HELPERS:
        tool = Path(filename).stem.removeprefix("radverk-")
        project = ROOT / "tools" / tool
        out = folder / tool
        subprocess.run(["dotnet", "restore", project, "--locked-mode"], check=True)
        subprocess.run(["dotnet", "build", project, "--no-restore", "-c", "Release",
                        "-p:UseAppHost=false", "-p:DebugType=None", "-o", out], check=True)
        # Only Radverk code goes into our release. Homebrew downloads Microsoft
        # dependencies from their original sources during installation.
        assemblies.append(out / filename)
    return assemblies


def write_formula(recipe, version, url, revision, digest):
    template = (ROOT / "scripts/radverk.rb.in").read_text(encoding="utf-8")
    rendered = (template.replace("@URL@", url).replace("@VERSION@", version)
                .replace("@SHA256@", digest)
                .replace("@REVISION@", f"  revision {revision}" if revision else ""))
    recipe.write_text(rendered, encoding="utf-8")
