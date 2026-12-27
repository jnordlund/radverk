use super::*;

impl Canvas<'_, '_> {
    pub(super) fn database_form(&mut self, form: &Form, area: Rect) {
        let Rect { x, y, width, .. } = area;
        let hint = match form.operation {
            Operation::Publish => self.publish_fields(form, area),
            Operation::Delete => unreachable!("drop database uses its own form"),
            Operation::Rename => {
                self.database_field(area, form, y + 8, "New name", &form.name, false);
                let db = &form.selected.as_ref().unwrap().name;
                self.f.render_widget(
                    Paragraph::new(format!("Database   {db}"))
                        .wrap(Wrap { trim: false })
                        .style(ink(FG).bold()),
                    Rect::new(x, y + 3, width, 5),
                );
                "Use a new name. Existing connections will not be forced closed."
            }
            Operation::Extract | Operation::Compare | Operation::Backup | Operation::Export => {
                self.export_fields(form, area)
            }
            Operation::Import | Operation::Restore => self.import_fields(form, area),
            Operation::Create => {
                self.database_field(area, form, y + 3, "Database", &form.name, false);
                "Use a new database name. Existing databases are never replaced."
            }
        };
        self.put(x, y + 9, width, hint, ink(FG));
        self.put(x, y + 10, width, form.error, ink(GOLD));
        if form.package_operation() {
            self.diagnostic_toggle(
                x,
                y + 12,
                form.diagnostics.enabled(),
                ToggleDiagnostics.into(),
            );
        }
        self.button(x, area.bottom(), CANCEL, selected(), Dismiss);
        let action = if form.operation == Operation::Restore {
            " Enter  Inspect "
        } else {
            " Enter  Review "
        };
        self.button(
            area.right() - 16,
            area.bottom(),
            action,
            ink(CYAN).bold(),
            Confirm,
        );
    }

    fn database_field(
        &mut self,
        area: Rect,
        form: &Form,
        row: u16,
        label: &str,
        value: &str,
        file: bool,
    ) {
        let Rect { x, width, .. } = area;
        let active = file == form.editing_file;
        let style = if active { selected() } else { ink(FG).bg(ROW) };
        self.put(x, row, 11, label, ink(if active { MINT } else { DIM }));
        let text = input_tail(value, (width - 15) as usize);
        let cursor = if active { "▏" } else { "" };
        let area = Rect::new(x + 11, row, width - 11, 1);
        self.f.buffer_mut().set_style(area, style);
        self.put(area.x, row, area.width, &format!(" {text}{cursor}"), style);
        self.hits
            .push((Rect::new(x, row, width, 1), DatabaseField(file)));
    }

    fn publish_fields(&mut self, form: &Form, area: Rect) -> &'static str {
        let Rect { x, y, width, .. } = area;
        self.database_field(area, form, y + 3, "DACPAC", &form.file, true);
        let update = form.selected.is_some();
        if update {
            self.put(
                x,
                y + 5,
                width,
                &clip(&format!("Update     {}", form.name), width),
                ink(GOLD).bold(),
            );
        } else {
            self.database_field(area, form, y + 5, "New DB", &form.name, false);
        }
        self.button(
            x,
            y + 7,
            if update {
                " F3  Create new "
            } else {
                " F3  Update selected "
            },
            ink(CYAN),
            TogglePublishMode,
        );
        if !update {
            self.put(
                x + 24,
                y + 7,
                width - 24,
                "Tab / ↑ ↓  Switch field",
                ink(DIM),
            );
        }
        self.button(
            x + 20,
            area.bottom(),
            " F4 History ",
            ink(CYAN),
            PublicationHistory,
        );
        if update {
            self.button(x + 24, y + 7, " F7 Backup ", ink(CYAN), BeforeBackup);
            self.button(x + 38, y + 7, " F8 Compare ", ink(CYAN), BeforeCompare);
        }
        "Trusted schema packages only. Review does not apply changes."
    }

    fn export_fields(&mut self, form: &Form, area: Rect) -> &'static str {
        let Rect { x, y, width, .. } = area;
        let compare = form.operation == Operation::Compare;
        let label = match form.operation {
            Operation::Backup => "Server file",
            Operation::Compare => "DACPAC",
            _ => "Save to",
        };
        self.database_field(area, form, y + 5, label, &form.file, true);
        if form.operation == Operation::Backup {
            self.button(
                x + 16,
                area.bottom(),
                " F3 Name ",
                ink(CYAN),
                BackupFilename,
            );
            self.button(
                x + 27,
                area.bottom(),
                " F4 History ",
                ink(CYAN),
                PublicationHistory,
            );
        }
        if compare {
            self.button(
                x + 20,
                area.bottom(),
                " F4 Select objects ",
                ink(CYAN),
                InteractiveCompare,
            );
            self.database_field(area, form, y + 7, "Save SQL", &form.script, false);
        }
        self.put(
            x,
            y + 3,
            11,
            if compare { "Target" } else { "Source" },
            ink(DIM),
        );
        self.put(
            x + 12,
            y + 3,
            width - 12,
            &clip(&form.name, width - 12),
            ink(FG).bold(),
        );
        if !compare {
            let hint = if form.operation == Operation::Backup {
                "Absolute path on SQL Server, inside the container if using Docker."
            } else {
                "Ctrl+U  Clear     ~/  Home directory"
            };
            self.put(x, y + 7, width, hint, ink(DIM));
        }
        match form.operation {
            Operation::Backup => "Choose a new .bak file. The server must be able to write there.",
            Operation::Compare => "Trusted .dacpac only. Tab / ↑ ↓ to set an optional .sql path.",
            Operation::Extract => "Choose a new .dacpac file. Schema only, without table data.",
            _ => "Choose a new .bacpac file. Existing files are never replaced.",
        }
    }

    fn import_fields(&mut self, form: &Form, area: Rect) -> &'static str {
        let Rect { x, y, width, .. } = area;
        let restore = form.operation == Operation::Restore;
        self.database_field(
            area,
            form,
            y + 3,
            if restore { "Server file" } else { "File" },
            &form.file,
            true,
        );
        self.database_field(area, form, y + 5, "Database", &form.name, false);
        self.put(
            x,
            y + 7,
            width,
            if form.sample.is_some() {
                "Tab / ↑ ↓  Field   Enter  Inspect · New database only"
            } else if restore {
                "Tab / ↑ ↓  Field   Enter  Inspect · Blank name suggests a target"
            } else {
                "Tab / ↑ ↓  Field    Ctrl+U  Clear    ~/  Home directory"
            },
            ink(DIM),
        );
        if form.sample.is_some() {
            "Trusted AdventureWorks .bak inside this container. No download."
        } else if restore {
            "Trusted .bak on SQL Server's local disk. Use a new database name."
        } else {
            "Choose an unused name. Radverk checks it before import."
        }
    }
}
