# Advanced installation

Use these steps to verify a Linux installer yourself or build matching SQL tools from source. For the standard packages, see [Getting started](getting-started.md).

## Verify the installer before running it

GitHub Actions signs a Sigstore attestation covering the Linux release files. Before deployment the [Pages workflow](https://github.com/jnordlund/radverk/blob/main/.github/workflows/linux-pages.yml) checks the checksum and build provenance of each installer against the workflow, tag and source commit. The one-line command trusts the script served by GitHub Pages and checks the installer's SHA-256 locally.

To verify the build independently, use a recent [GitHub CLI](https://cli.github.com/manual/gh_attestation_verify) in an empty directory. The following commands select the latest stable release and check its workflow, tag and source commit. To check a specific release or preview, set `tag` to its exact tag instead.

```sh
(
  set -e
  case "$(uname -sm)" in
    'Linux x86_64') installer=radverk-linux.sh ;;
    'Linux aarch64') installer=radverk-linux-aarch64.sh ;;
    *) echo 'Unsupported platform' >&2; exit 1 ;;
  esac
  repo=jnordlund/radverk
  tag=$(gh release view --repo "$repo" --json tagName --jq .tagName)
  commit=$(gh api "repos/$repo/commits/refs%2Ftags%2F$tag" --jq .sha)
  gh release download "$tag" --repo "$repo" --pattern "$installer"
  gh attestation verify "$installer" --repo "$repo" \
    --signer-workflow "$repo/.github/workflows/linux-package.yml" \
    --source-ref "refs/tags/$tag" --source-digest "$commit" --deny-self-hosted-runners
  sh "$installer" --with-tools
)
```

Omit `--with-tools` to install Radverk with its terminal interface, CLI and MCP server without downloading the optional .NET tools. The installer pins a separate checksum for each tool download.

## Build the optional tools

Homebrew and the standard Linux installer include both tools. For a manual installation, install the [.NET 10 SDK](https://dotnet.microsoft.com/download/dotnet/10.0) and check out the source for your installed release. If you unpacked the macOS archive, use `./radverk` in the first command.

```sh
version=$(radverk --version) &&
  git clone --branch "v${version#radverk }" --depth 1 https://github.com/jnordlund/radverk.git radverk-source &&
  cd radverk-source
```

### SQL formatting and syntax checks

Build the [SQL helper](https://github.com/jnordlund/radverk/tree/main/tools/sql) for [live syntax checks, formatting and running the current statement](editor.md). It also [checks agent SQL](agent-permissions.md#how-radverk-checks-custom-sql) before `query` and `explain`. Rebuild it from the same checkout when you update Radverk.

```sh
dotnet restore tools/sql --locked-mode
dotnet publish tools/sql -c Release --no-restore -o "$HOME/.local/share/radverk/sql"
```

### BACPAC and DACPAC

Build the [DacFx helper](https://github.com/jnordlund/radverk/tree/main/tools/bacpac) for [database packages and schema comparisons](database-tools.md). With a SQL login, the matching helper enforces [certificate pins](database-tools.md#certificate-pins) for BACPAC transfers, DACPAC extraction and publishing, and schema comparisons.

```sh
dotnet restore tools/bacpac --locked-mode
dotnet publish tools/bacpac -c Release --no-restore -o "$HOME/.local/share/radverk/bacpac"
```
