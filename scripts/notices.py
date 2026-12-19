"""Collect notices for the packages Cargo actually built for this installation."""
from collections import defaultdict
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
# These crates omit their workspace license files. Match the bundled copies to the upstream revisions.
WORKSPACES = {
    ("asn1-rs-impl", "0.2.0"): ("asn1-rs-impl", "a20e5f7319c896737ad0f2557037817b91ad854f"),
    ("block2", "0.6.2"): ("objc2", "b4167b582b2f75f9a1be75495c41b765344fd03c"),
    ("objc2", "0.6.5"): ("objc2", "d7d2fa23ceaa5e6096c923b081040e5d81b3b9df"),
    ("objc2-encode", "4.1.0"): ("objc2", "8d214f5477365ffcbcbb7de058c86ed9a518efb7"),
}
# Check the extra notices as well as the primary license text. Do not
# silently drop these when a future crate changes its packaging.
EXTRA = {
    "encoding_rs": "LICENSE-WHATWG",
    "unicode-ident": "LICENSE-UNICODE",
    "security-framework": "THIRD_PARTY",
    "tracing-core": "src/spin/LICENSE",
}
# ring's top-level LICENSE is an index. Require the actual texts at their
# reviewed paths so the bundled once_cell license cannot stand in for BoringSSL.
ISC = b"permission to use, copy, modify, and/or distribute"
RING_NOTICES = {
    "LICENSE": b"license-other-bits",
    "LICENSE-BoringSSL": b"apache license",
    "LICENSE-other-bits": ISC,
    "third_party/fiat/LICENSE": b"apache license",
    "src/polyfill/once_cell/LICENSE-APACHE": b"apache license",
    "src/polyfill/once_cell/LICENSE-MIT": b"permission is hereby granted",
}
NOTICE = re.compile(r"^(licen[cs]e|notice|copying|copyright|unlicense|third[-_ ]?party|attribution)([._-]|$)", re.I)


def package_files(package):
    name, version = package["name"], package["version"]
    root = Path(package["manifest_path"]).parent
    files = {f.relative_to(root).as_posix(): f for f in root.rglob("*")
             if NOTICE.match(f.name) and f.is_file() and not f.is_symlink()}
    if name in {crate for crate, _ in WORKSPACES}:
        if (name, version) not in WORKSPACES:
            raise ValueError(f"Review the workspace license for {name} {version}")
        folder, revision = WORKSPACES[name, version]
        info = json.loads((root / ".cargo_vcs_info.json").read_text())
        if info["git"]["sha1"] != revision:
            raise ValueError(f"Review the license source for {name} {version}")
        names = ["LICENSE-MIT"] if folder == "asn1-rs-impl" else ["LICENSE.md", "LICENSE.txt"]
        for filename in names:
            files["workspace/" + filename] = ROOT / "licenses" / folder / filename
    if package.get("license_file"):
        filename = package["license_file"]
        if filename not in files:
            raise ValueError(f"Review the license file for {name} {version} ({filename})")
    if name in EXTRA and EXTRA[name] not in files:
        raise ValueError(f"Missing {EXTRA[name]} for {name} {version}")
    texts = {key: f.read_bytes() for key, f in sorted(files.items())}
    declaration = package["license"]
    if not all(texts.values()):
        raise ValueError(f"Missing license text for {name} {version} ({declaration})")
    # Only accept the expressions reviewed for this project. Check that a
    # complete primary option is present even for crates shipping only one.
    if (declaration, name) in {
        ("(Apache-2.0 OR MIT) AND BSD-3-Clause", "encoding_rs"),
        ("(MIT OR Apache-2.0) AND Unicode-3.0", "unicode-ident"),
        ("CC0-1.0 OR MIT-0 OR Apache-2.0", "constant_time_eq"),
    } or declaration in {
        "MIT", "MIT OR Apache-2.0", "Apache-2.0 OR MIT", "MIT/Apache-2.0",
        "Apache-2.0/MIT", "Unlicense OR MIT", "BSD-2-Clause OR Apache-2.0 OR MIT",
        "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT", "Apache-2.0 OR ISC OR MIT",
    }:
        marker = b"permission is hereby granted"
    elif declaration in {"Apache-2.0", "Apache-2.0 OR BSL-1.0"}:
        marker = b"apache license"
    elif declaration == "BSD-3-Clause":
        marker = b"neither the name of the copyright holder"
    elif declaration == "Unicode-3.0":
        marker = b"unicode license v3"
    elif declaration == "ISC":
        marker = ISC
    elif (declaration, name) == ("Apache-2.0 AND ISC", "ring"):
        for filename, required in RING_NOTICES.items():
            if required not in texts.get(filename, b"").lower():
                raise ValueError(f"Missing {filename} license text for {name} {version}")
        return texts
    elif declaration == "Zlib":
        marker = b"permission is granted to anyone"
    else:
        raise ValueError(f"Review {name} {version} license {declaration}")
    if not any(marker in text.lower() for text in texts.values()):
        raise ValueError(f"Missing license text for {name} {version} ({declaration})")
    return texts


def write_notices(metadata, messages, folder):
    packages = {p["id"]: p for p in metadata["packages"]}
    ids = {m["package_id"] for m in map(json.loads, messages.splitlines())
           if m["reason"] == "compiler-artifact"}
    root = metadata["resolve"]["root"]
    if root not in ids or len(ids) == 1 or not ids.issubset(packages):
        raise ValueError("Cannot match the installed artifacts to the locked Cargo metadata")
    ids.remove(root)

    # Group byte-identical texts, preserving the path and version for every use.
    contents = defaultdict(list)
    index = []
    for package_id in sorted(ids):
        p = packages[package_id]
        label = f'{p["name"]} {p["version"]}'
        index.append(f'{label}  [{p["license"]}]')
        for filename, data in package_files(p).items():
            contents[data].append(f"{label} / {filename}")

    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], cwd=ROOT, text=True).strip()
    docs = Path(sysroot) / "share/doc"
    rust = next((docs / d for d in ("rust", "rustc")
                 if (docs / d / "COPYRIGHT-library.html").is_file()), None)
    if not rust:
        raise ValueError("Missing Rust standard library notices in the active toolchain")
    copyright_file = rust / "COPYRIGHT-library.html"
    for license_id in ("MIT", "Apache-2.0", "LLVM-exception", "BSD-2-Clause", "Unicode-3.0"):
        path = rust / "licenses" / (license_id + ".txt")
        contents[path.read_bytes()].append("Rust standard library / " + path.name)

    notices = folder / "THIRD-PARTY-NOTICES.txt"
    with notices.open("wb") as out:
        out.write(b"Radverk third-party notices\n\n"
                  b"Cargo packages built for this installation, including build tools.\n"
                  b"See COPYRIGHT-library.html for Rust standard library credits.\n\n")
        out.write("\n".join(sorted(index)).encode())
        for text, sources in contents.items():
            out.write(b"\n\n" + b"=" * 72 + b"\n")
            out.write("\n".join(sources).encode() + b"\n\n")
            out.write(text)
    print(f"PASS  Notices for {len(ids)} Cargo packages and the Rust standard library", flush=True)
    return [ROOT / "LICENSE", notices, copyright_file]
