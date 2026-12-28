# Interface settings

Choose a layout, theme and keyboard preferences. See [panel sizes and presets](getting-started.md#arrange-the-workspace) and [custom shortcuts](shortcuts.md#edit-workspace-keys).

Press `Ctrl+P`, search for **Settings** and press `Enter`. Use `/` to search, then `Enter` to finish. Use `Tab` to select **Global**, **Profile** (the active query tab’s saved profile) or **Session**. A session override applies to every tab until exit. The effective value shows its source. Session wins over Profile, then Global, then the built-in default. Explicit `RADVERK_TX_WARN_SECONDS` and `RADVERK_NOTIFY_SECONDS` environment values take precedence.

Select the transaction warning or query notification delay. Press `Enter` to cycle values, including **Off**. Press `r` to inherit again. `Ctrl+S` applies the draft. `Esc` discards it. Global and profile choices live in `interface.json` beside the profile configuration.

Use `x` to export the selected draft layer to a new JSON file. Use `i` to replace the selected layer in the draft and review before applying. Exports contain only interface preferences. They omit profile IDs, credentials, permissions, SQL and history. Unknown fields and future versions are rejected.

Under **Appearance**, choose square or rounded frames, mint or blue panel focus and normal or high contrast. High contrast strengthens text and borders while retaining environment labels and warning colors. These choices follow the same layer and preview rules as the theme. Select **Appearance · theme** and press `Enter` to preview Light or Dark across the workspace, including dialogs. Check the effective layer if another choice takes precedence. Press `Esc` to discard the preview. Select **Keys · Layout / Project** to swap `F1` and `Ctrl+B` as a pair. This keeps both actions reachable. Use `t` to inspect a key before applying the draft.
