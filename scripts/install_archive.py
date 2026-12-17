"""Read local Radverk packages and compare their contents with an installed keg."""
from dataclasses import dataclass
import hashlib
from io import BytesIO
from pathlib import Path
import tarfile


DOCUMENTS = ("LICENSE", "THIRD-PARTY-NOTICES.txt", "COPYRIGHT-library.html")


def sha256(data):
    return hashlib.sha256(data).hexdigest()


@dataclass
class Package:
    name: str
    data: bytes
    digest: str
    files: dict

    @classmethod
    def read(cls, path, *, previous=False):
        data = path.read_bytes()
        digest = sha256(data)
        if previous:
            checksum = path.with_name(path.name + ".sha256")
            if checksum.read_text(encoding="ascii") != f"{digest}  {path.name}\n":
                raise ValueError("Previous archive does not match its .sha256 file")
        files = {}
        with tarfile.open(fileobj=BytesIO(data), mode="r:gz") as archive:
            for entry in archive:
                if (not entry.isfile() or entry.name in files
                        or entry.name not in ("radverk", *DOCUMENTS) or not entry.size):
                    raise ValueError(f"Unexpected archive entry: {entry.name}")
                if entry.name == "radverk" and not entry.mode & 0o111:
                    raise ValueError("The archived binary is not executable")
                files[entry.name] = sha256(archive.extractfile(entry).read())
        if files.keys() != {"radverk", *DOCUMENTS}:
            raise ValueError("Incomplete Radverk archive")
        return cls(path.name, data, digest, files)

    def check_upgrade_from(self, previous):
        if self.name != previous.name:
            raise ValueError(f"Expected an earlier build named {self.name} for this revision test")
        if self.files["radverk"] == previous.files["radverk"]:
            raise ValueError("The previous and current archives contain the same binary")

    def check_keg(self, keg: Path):
        for name, digest in self.files.items():
            path = keg / ("bin" if name == "radverk" else "share/doc/radverk") / name
            if sha256(path.read_bytes()) != digest:
                raise RuntimeError(f"Installed {name} does not match its archive")
