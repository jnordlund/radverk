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
        # A previous publish can leave a DLL with a local PDB path in obj/.
        # Isolate both restore and build, including the compiler intermediates.
        intermediates = folder / "artifacts"
        artifacts = ["--artifacts-path", intermediates]
        subprocess.run(["dotnet", "restore", project, "--locked-mode", *artifacts], check=True)
        subprocess.run(["dotnet", "build", project, "--no-restore", "-c", "Release",
                        *artifacts, "-p:UseAppHost=false", "-p:DebugType=None",
                        # The regex generator hashes its source path into type names.
                        f"-p:PathMap={intermediates}=/radverk-build/obj", "-o", out], check=True)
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
