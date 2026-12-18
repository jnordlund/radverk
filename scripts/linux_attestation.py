"""Verify Sigstore build provenance before a Linux draft or Pages deployment."""
import subprocess
import time


def verification_command(path, repo, tag, commit):
    return ["gh", "attestation", "verify", str(path), "--repo", repo,
            "--signer-workflow", f"{repo}/.github/workflows/linux-package.yml",
            "--source-ref", f"refs/tags/{tag}", "--source-digest", commit,
            "--deny-self-hosted-runners"]


def verify_provenance(path, repo, tag, commit):
    # A newly uploaded attestation can take a moment to appear in GitHub's API.
    for delay in (1, 2, 4, 8, None):
        try:
            subprocess.run(verification_command(path, repo, tag, commit), check=True)
            return
        except subprocess.CalledProcessError:
            if delay is None:
                raise
            time.sleep(delay)
