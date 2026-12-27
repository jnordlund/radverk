# Crossterm 0.29.0 for Radverk

This directory contains the MIT-licensed library from [crossterm 0.29.0](https://crates.io/crates/crossterm/0.29.0) ([source revision](https://github.com/crossterm-rs/crossterm/tree/36d95b26a26e64b0f8c12edfe11f410a6d56a812)). The original crate archive has SHA-256 `d8b9f2e4c67f833b660cdb0a3523065869fb35570177239812ed4c905aeff87b`.

Radverk uses the Unix `use-dev-tty` backend. A short read ending with ESC can split a paste marker or key sequence. The parser is private, and by the time the application receives an Escape event the original framing has been lost. See [Radverk #142](https://github.com/jnordlund/radverk/issues/142) and [Crossterm #993](https://github.com/crossterm-rs/crossterm/issues/993).

## Local changes

- [tty.rs](src/event/source/unix/tty.rs) polls before each read and gives a lone ESC up to 25 ms for a continuation. Incomplete sequences and paste contents survive subsequent polls. The application can still wake earlier for its own deadlines.
- When a second ESC follows a pending ESC, the same backend emits the first and keeps the second as a possible key or paste prefix. This also applies across read boundaries.
- [parse.rs](src/event/sys/unix/parse.rs) discards SGR wheel releases (`m`). Xterm reports both a press and a release for horizontal wheel buttons. Only the press (`M`) should move the cursor.
- [style.rs](src/style.rs) omits color commands entirely when `NO_COLOR` disables color. Empty SGR parameters would reset bold and underline just before the terminal draws the selected cells.
- [unix.rs](src/terminal/sys/unix.rs) removes redundant parentheses flagged by the compiler.
- The copy includes `src/`, `LICENSE` and `Cargo.toml.orig` as `Cargo.toml`, with line endings and trailing whitespace normalized. Publishing is disabled and the example targets are omitted.

When upstream handles short reads, standalone Escape, SGR wheel releases and text attributes with `NO_COLOR`, remove the root Cargo patch and this directory, update the lockfile and run [the PTY regression suite](../../scripts/test-input.py) on macOS and Linux.
