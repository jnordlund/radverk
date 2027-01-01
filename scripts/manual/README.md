# Verify the English manual

Run these commands from the repository root with Rust stable, Python 3, Node 22 or later and Google Chrome.

```sh
python3 scripts/manual/check.py
cargo test --locked --bin radverk manual_saved_plans_compare_offline
python3 -m venv target/docs-env
target/docs-env/bin/python -m pip install -r requirements-docs.txt
target/docs-env/bin/zensical build --clean --strict
python3 scripts/manual/links.py
npm ci --prefix scripts/manual --ignore-scripts
node scripts/manual/browser.cjs
```

On Linux use `python3 scripts/manual/check.py --cli-only` for the first command. The terminal screenshots use the macOS version of Radverk. Both platforms parse the command examples with Clap, compare the documented MCP tools with the local server's schemas and check matching keyboard help entries. The checks do not dispatch the examples, invoke MCP tools or contact a database.

The macOS replay runs the ignored Rust tests in separate processes with temporary profiles and synthetic data. It writes 120 × 40 terminal cells and plain text to `target/manual/frames/`. The connection and server results are fixtures. The browser test serves the local site and the built manual through Playwright request interception. It needs no web server.

## Update a walkthrough

The welcome screen shows the version from `Cargo.toml`. When you change it, replay the walkthrough on macOS and refresh `setup-welcome` with `node scripts/manual/render.cjs setup-welcome`. Review the image and update the manifest as described below.

1. Update the Rust scenario and the corresponding steps in the manual. Run the replay. A changed step should fail the comparison with `frames.tsv`.
2. Inspect the new terminal text. Regenerate affected images on macOS with Menlo, for example `node scripts/manual/render.cjs column-3`. With no arguments this rewrites all existing walkthrough images. Matching website images are copied automatically.
3. Review each image, key and caption together. Check that the image contains only synthetic data. For changes to the Store example, rebuild the download with `python3 scripts/manual/store.py`.
4. Only after review, run `python3 scripts/manual/check.py --accept` to record the step order, keys, normalized cell hashes, image hashes and captions. Inspect the manifest diff and run all checks again without `--accept`.

The checks detect drift from reviewed examples. Live authentication, real server behavior and physical terminal interaction require separate testing.
