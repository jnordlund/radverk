"""Native Linux release targets and the asset names shared by packaging, drafts and Pages."""
from dataclasses import dataclass
from pathlib import Path


def installer_template(name):
    template = Path(__file__).with_name(name).read_text()
    transaction = Path(__file__).with_name("install-transaction.sh.in").read_text()
    return template.replace("@TRANSACTION@", transaction.rstrip())


@dataclass(frozen=True)
class Target:
    arch: str
    interpreter: str
    runtime: str
    runtime_sha256: str

    @property
    def triple(self):
        return f"{self.arch}-unknown-linux-gnu"

    @property
    def suffix(self):
        # Keep the original installer and recipe names for x86-64.
        return "" if self.arch == "x86_64" else f"-{self.arch}"

    @property
    def installer(self):
        return f"radverk-linux{self.suffix}.sh"

    @property
    def recipe(self):
        return f"PKGBUILD{self.suffix}"

    def archive(self, version):
        return f"radverk-{version}-{self.triple}.tar.gz"


TARGETS = (
    Target("x86_64", "/lib64/ld-linux-x86-64.so.2", "linux-x64",
           "44eba45968ab7c657bb4eed34de8833c0e682703ab86d0748bb837f0e349f123"),
    Target("aarch64", "/lib/ld-linux-aarch64.so.1", "linux-arm64",
           "219cce608c7d8d1c80190c6417a7ebb92cd8889fab6c709bab765707fc8c580a"),
)
