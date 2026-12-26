use super::*;

impl Canvas<'_, '_> {
    pub(super) fn footer(&mut self, app: &App, r: Rect) {
        self.f.render_widget(Block::bordered().style(ink(EDGE)), r);
        self.layout_bar(app, r);
        let y = r.y + 1;
        let mut x = r.x + 2;
        self.button(
            r.right() - 20,
            r.bottom() - 1,
            " Ctrl+P Commands ",
            ink(CYAN).bold(),
            Palette,
        );
        if app.live() {
            use crate::query::TransactionState::*;
            let (label, color) = match app.tab().transaction_state() {
                Ready => (" F12 TX · None ", CYAN),
                Open => (" F12 TX · Open ", GOLD),
                Busy => (" F12 TX · Busy ", DIM),
                Unavailable => (" F12 TX · N/A ", DIM),
                Closed => (" F12 TX · Closed ", GOLD),
                Unknown => (" F12 TX · Unknown ", RED),
            };
            self.button(
                r.right() - 40,
                r.bottom() - 1,
                label,
                ink(color).bold(),
                Transactions,
            );
        } else {
            self.button(
                r.right() - 32,
                r.bottom() - 1,
                if app.editing {
                    " Connect "
                } else {
                    " c Connect "
                },
                selected(),
                Connect,
            );
        }
        if app.focus == Pane::Editor {
            self.syntax_bar(app, r);
        }
        if app.focus == Pane::Results && !app.tab().grid.messages && app.tab().query.stats.is_none()
        {
            let g = &app.tab().grid;
            let hidden = g.cols.iter().filter(|c| c.hidden).count();
            let label = if hidden > 0 && r.width < 90 {
                format!(" v · {hidden} hidden ")
            } else if hidden > 0 {
                format!(" v Columns · {hidden} hidden ")
            } else {
                " v Columns ".into()
            };
            self.button(
                r.x + 2,
                r.bottom() - 1,
                &label,
                ink(if app.tab().can_arrange() { CYAN } else { DIM }),
                Columns,
            );
            self.button(
                r.x + 4 + label.width() as u16,
                r.bottom() - 1,
                " = Sum ",
                ink(if g.visible.is_empty() { DIM } else { CYAN }),
                Sum,
            );
            let x = r.x + 11 + label.width() as u16;
            self.button(
                x,
                r.bottom() - 1,
                " d Compare ",
                ink(if app.tab().comparable() { CYAN } else { DIM }),
                CompareData,
            );
        }
        // Keep Find and CSV clickable alongside Design at 80 columns.
        let compact =
            app.live() && app.focus == Pane::Objects && app.databases.is_none() && r.width < 94;
        let end = r.right() - if compact { 19 } else { 30 };
        self.button(end, y, " ? Help ", ink(CYAN).bold(), Help);
        self.put(
            end + 9,
            y,
            20,
            if app.tab().query.transaction {
                if compact {
                    "TX OPEN"
                } else {
                    "OPEN TRANSACTION"
                }
            } else if compact {
                "LIVE SQL"
            } else if app.live() {
                "radverk · LIVE SQL"
            } else {
                "SIMULATED · Samples"
            },
            ink(if app.tab().query.transaction {
                GOLD
            } else {
                MINT
            })
            .bold(),
        );
        if r.width < 100 && !app.maximized {
            self.button(
                x,
                y,
                "Panels ",
                ink(MINT),
                Focus(if app.focus.in_sidebar() {
                    Pane::Results
                } else {
                    Pane::Connections
                }),
            );
            x += 8
        }
        if let Some(sharing) = app.sharing_label() {
            let width = (end - x).min(64);
            let label = if sharing.width() > usize::from(width) {
                clip(&sharing.replace("Full read access", "Full read"), width)
            } else {
                sharing
            };
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            let action = ManageAgent;
            #[cfg(not(any(target_os = "macos", target_os = "linux")))]
            let action = Agents;
            self.button(x, y, &label, ink(GOLD).bold(), action);
            x += label.width() as u16;
            if end <= x + 2 {
                return;
            }
            x += 2;
        }
        if !app.notice.is_empty() {
            self.put(x, y, end - x, &clip(&app.notice, end - x), ink(GOLD));
            return;
        }
        let detail = if app.tab().grid.detail {
            "Close"
        } else {
            "Details"
        };
        let pin = if app.tab().grid.cols[app.tab().grid.col].pinned {
            "Unpin"
        } else {
            "Pin"
        };
        let object_kind = app
            .sources
            .get(app.target)
            .and_then(|s| s.object(app.table))
            .map(|o| o.kind);
        use radverk::db::Kind;
        let actions: &[_] = match app.focus {
            Pane::Connections if app.sources.get(app.target).is_some_and(|s| s.retired) => {
                &[("p", "Profiles", Profiles)]
            }
            Pane::Connections if app.connections.group.is_some() => &[
                ("Enter", "Toggle", ToggleGroup(None)),
                ("g", "Edit group", EditGroup),
                ("p", "Profiles", Profiles),
            ],
            #[cfg(target_os = "linux")]
            Pane::Connections if app.live() && !app.sources[app.target].profile.uses_password() => {
                &[
                    ("Enter", "Connect", Target(app.target)),
                    ("p", "Profiles", Profiles),
                    ("r", "Refresh", Refresh),
                    ("n", "New", New),
                ]
            }
            Pane::Connections if app.live() => &[
                ("Enter", "Connect", Target(app.target)),
                #[cfg(target_os = "linux")]
                ("u", "Password", SessionPassword),
                ("p", "Profiles", Profiles),
                ("r", "Refresh", Refresh),
                ("n", "New", New),
            ],
            Pane::Connections => &[
                ("p", "Profiles", Profiles),
                ("n", "New query", New),
                ("2", "Objects", Focus(Pane::Objects)),
            ],
            Pane::Objects if app.databases.is_some() => &[
                ("c", "Create", CreateDatabase),
                ("i", "Import BACPAC", ImportBacpac),
                (
                    "x",
                    if r.width < 100 {
                        "Export"
                    } else {
                        "Export BACPAC"
                    },
                    ExportBacpac(app.table),
                ),
                ("Enter", "Open", Table(app.table)),
                ("/", "Find", FindObject),
                ("d", "Back", ListDatabases),
                ("r", "Refresh", Refresh),
            ],
            Pane::Objects if app.live() && object_kind.is_none() => &[
                ("Enter", "Expand", Table(app.table)),
                ("g", "Design", Designer),
                ("c", "CSV", NewCsv),
                ("/", "Find", FindObject),
                ("r", "Refresh", Refresh),
            ],
            Pane::Objects if matches!(object_kind, Some(Kind::Procedure | Kind::Function)) => &[
                ("s", "Script as", Scripts),
                ("Enter", "Expand", Table(app.table)),
                ("g", "Design", Designer),
                ("c", "CSV", NewCsv),
                ("/", "Find", FindObject),
                ("r", "Refresh", Refresh),
            ],
            Pane::Objects if object_kind == Some(Kind::Table) => &[
                ("v", "Preview", Preview(app.table)),
                ("s", "Script as", Scripts),
                ("g", "Design", Designer),
                ("c", "CSV", NewCsv),
                ("/", "Find", FindObject),
                ("k", "Keys", Inspect(Section::Keys, app.table)),
                ("r", "Refresh", Refresh),
            ],
            Pane::Objects if app.live() => &[
                ("v", "Preview", Preview(app.table)),
                ("s", "Script as", Scripts),
                ("g", "Design", Designer),
                ("c", "CSV", NewCsv),
                ("/", "Find", FindObject),
                ("r", "Refresh", Refresh),
                ("Enter", "Expand", Table(app.table)),
            ],
            Pane::Objects => &[
                ("v", "Preview", Preview(app.table)),
                ("Enter", "Expand", Table(app.table)),
                ("n", "New", New),
            ],
            Pane::Queries => &[
                ("Enter", "Open", Switch(app.tab_cursor)),
                ("F3", "Library", Library),
                ("n", "New", New),
                ("h", "History", History),
                ("Ctrl+W", "Close", Close),
            ],
            Pane::Editor if app.editing => &[
                ("Esc", "Done", Focus(Pane::Editor)),
                (
                    "F2",
                    "Tools",
                    EditorCommand(crate::editor::commands::Command::Menu),
                ),
                ("Ctrl+Space", "Suggest", Suggest),
                ("F3", "Library", Library),
                ("Ctrl+Z", "Undo", Undo),
                ("Ctrl+Y", "Redo", Redo),
                ("Ctrl+C", "Copy", Copy),
            ],
            Pane::Editor if app.live() => &[
                ("Enter", "Edit", Editor),
                (
                    "F2",
                    "Tools",
                    EditorCommand(crate::editor::commands::Command::Menu),
                ),
                ("F3", "Library", Library),
                ("Ctrl+O", "Open", Open),
                ("Ctrl+S", "Save", Save),
            ],
            Pane::Editor => &[
                ("Enter", "Edit", Editor),
                (
                    "F2",
                    "Tools",
                    EditorCommand(crate::editor::commands::Command::Menu),
                ),
                ("F5", "Run", Run),
                ("n", "New", New),
            ],
            Pane::Results if app.tab().query.stats.is_some() => {
                &[("Esc", "Results", Results), ("F6", "Cancel query", Cancel)]
            }
            Pane::Results if app.tab().grid.messages && app.tab().cell.object.is_some() => {
                &[("r", "Reload", Reload), ("m", "Results", Results)]
            }
            Pane::Results if app.tab().grid.messages => &[("m", "Results", Results)],
            Pane::Results if app.tab().origin.is_some() && app.tab().preview => &[
                ("b", "Back", BackToSource),
                ("l", "Related", Relations),
                ("r", "Reload", Reload),
                ("y", "Copy", Copy),
                ("x", "Export", Export),
                ("Enter", detail, Detail),
            ],
            Pane::Results if app.live() && app.tab().preview => &[
                ("e", "Edit cell", Edit),
                ("r", "Reload", Reload),
                ("y", "Copy", Copy),
                ("x", "Export", Export),
                ("Enter", detail, Detail),
                ("p", pin, Pin),
                ("/", "Filter", Filter),
                ("s", "Sort", Sort(app.tab().grid.col)),
                ("a", "Fit", Fit(app.tab().grid.col)),
            ],
            Pane::Results => &[
                ("Enter", detail, Detail),
                ("y", "Copy", Copy),
                ("x", "Export", Export),
                ("p", pin, Pin),
                ("/", "Filter", Filter),
                ("s", "Sort", Sort(app.tab().grid.col)),
                ("a", "Fit", Fit(app.tab().grid.col)),
                ("e", "Edit cell", Edit),
            ],
        };
        for &(key, name, action) in actions {
            let len = (key.width() + name.width() + 1) as u16;
            if x + len > end {
                break;
            }
            self.put(x, y, len, key, ink(CYAN).bold());
            self.put(
                x + key.width() as u16 + 1,
                y,
                len,
                name,
                ink(if action == Edit && app.tab().editable().is_err() {
                    DIM
                } else {
                    FG
                }),
            );
            self.hits.push((Rect::new(x, y, len, 1), action));
            x += len + 2;
        }
    }
}
