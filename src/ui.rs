mod about;
mod activity;
mod browse;
mod columns;
mod compare;
mod connections;
mod containers;
mod csv_create;
mod database;
mod designer;
mod documents;
mod drop_database;
mod editor;
mod editor_tools;
mod footer;
mod grid;
mod help;
mod history;
mod insert;
mod inspection;
mod jobs;
mod layout;
mod library;
mod live;
mod metadata;
mod object_search;
mod objects;
mod palette;
mod plan;
mod popup;
mod procedure;
mod profiler;
mod profiles;
mod project;
mod results;
mod review;
mod schema_compare;
mod security;
mod settings;
mod sidebar;
mod sql_review;
mod store;
mod target;
use target::TargetLine;

use crate::{
    app::{
        Action::{self, *},
        App, Dialog, Pane,
    },
    demo,
    dialog::{
        Actions, Approval, ApprovalHook, Draw, Jobs, Key, Modal, ModalOutcome, Paste, ScreenKey,
        Wheel, input, kind,
    },
    grid::Grid,
};
use radverk::{
    db::{execution::Mode, metadata::Section},
    elapsed::{elapsed, query_time},
    storage::{Environment, ProfileColor},
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    widgets::{Block, Clear, Paragraph, Wrap},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::{
    browse::Command::*, provision::Command::*, relations::Command::*, rows::Command::*,
    syntax::Command::*,
};

const BG: Color = Color::Rgb(16, 20, 29);
const FG: Color = Color::Rgb(229, 234, 244);
const EDGE: Color = Color::Rgb(111, 131, 157);
const DIM: Color = Color::Rgb(151, 168, 191);
const LINE: Color = Color::Rgb(72, 86, 106);
const MINT: Color = Color::Rgb(105, 239, 170);
const CYAN: Color = Color::Rgb(98, 229, 239);
const GOLD: Color = Color::Rgb(243, 216, 113);
const RED: Color = Color::Rgb(255, 123, 128);
const ROW: Color = Color::Rgb(35, 56, 75);
const RANGE: Color = Color::Rgb(37, 76, 88);

// Shared workspace roles. Colour always accompanies text or a distinct border.
const FOCUS: Color = MINT;
const SHORTCUT: Color = CYAN;
const CAUTION: Color = GOLD;
const DANGER: Color = RED;
const COMPACT_WIDTH: u16 = 100;

fn env_color(env: Environment) -> Color {
    match env {
        Environment::Local => MINT,
        Environment::Dev => CYAN,
        Environment::Stage => CAUTION,
        Environment::Prod => DANGER,
    }
}
fn ink(c: Color) -> Style {
    Style::new().fg(c).bg(BG)
}
fn selected() -> Style {
    ink(MINT).bg(Color::Rgb(22, 65, 65)).bold()
}
fn display_text(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { '�' } else { c })
        .collect()
}
fn input_tail(value: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let mut used = 0;
    for (i, g) in value.grapheme_indices(true).rev() {
        used += g.width();
        // Keep the last character (or caret) visible after adding the ellipsis.
        if used > width || (used == width && i != 0) {
            return format!("…{}", &value[i + g.len()..]);
        }
    }
    value.to_owned()
}
fn clip(s: &str, n: u16) -> String {
    if s.width() <= n as usize {
        return s.into();
    }
    if n == 0 {
        return String::new();
    }
    let mut width = 0;
    let mut out = String::new();
    for g in s.graphemes(true) {
        width += g.width();
        if width >= n as usize {
            break;
        }
        out.push_str(g)
    }
    out.push('…');
    out
}

pub(crate) struct Canvas<'a, 'b> {
    f: &'a mut Frame<'b>,
    hits: HitTargets,
}

// Buttons, list items and custom hit areas all accept feature commands.
// Store a single action type for hit testing, dragging and double clicks.
struct HitTargets(Vec<(Rect, Action)>);

impl HitTargets {
    fn push(&mut self, (area, action): (Rect, impl Into<Action>)) {
        self.0.push((area, action.into()));
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}

impl Canvas<'_, '_> {
    fn dialog_frame(&mut self, b: Rect, title: &str) {
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(FOCUS))
                .title(title),
            b,
        );
    }
    fn diagnostic_toggle(&mut self, x: u16, y: u16, enabled: bool, action: Action) {
        let (label, style) = if enabled {
            (" F2  [x] Diagnostics ", selected())
        } else {
            (" F2  [ ] Diagnostics ", ink(CYAN))
        };
        self.button(x, y, label, style, action);
        self.put(
            x + 23,
            y,
            44,
            "Redacted errors · This operation only",
            ink(DIM),
        );
    }

    fn diagnostic(&mut self, x: u16, y: u16, width: u16, d: &radverk::diagnostics::Detail) {
        self.put(
            x,
            y,
            width,
            &format!("Diagnostics · {}", d.provider),
            ink(MINT).bold(),
        );
        for (i, (label, value)) in [
            ("Stage", d.stage),
            ("Code", d.code.as_str()),
            ("Next", d.next),
        ]
        .into_iter()
        .enumerate()
        {
            let row = y + 1 + i as u16;
            self.put(x, row, 7, label, ink(DIM));
            self.put(
                x + 7,
                row,
                width - 7,
                value,
                ink(if i == 1 { GOLD } else { FG }),
            );
        }
    }

    fn put(&mut self, x: u16, y: u16, w: u16, text: &str, style: Style) {
        if w > 0 {
            self.f
                .buffer_mut()
                .set_stringn(x, y, text, w as usize, style);
        }
    }
    fn button(&mut self, x: u16, y: u16, label: &str, style: Style, a: impl Into<Action>) {
        let w = label.width() as u16;
        if x.saturating_add(w) > self.f.area().right() || y >= self.f.area().bottom() {
            return;
        }
        self.put(x, y, w, label, style);
        self.hits.push((Rect::new(x, y, w, 1), a))
    }
    // Register the arrows after the row so they take precedence over its default click.
    fn choice(&mut self, area: Rect, value: &str, style: Style, command: impl Fn(isize) -> Action) {
        let value = clip(value, area.width - 6);
        self.button(area.x, area.y, "◀  ", style, command(-1));
        self.put(area.x + 3, area.y, area.width - 6, &value, style);
        self.button(
            area.x + 3 + value.width() as u16,
            area.y,
            "  ▶",
            style,
            command(1),
        );
    }
    fn panel(
        &mut self,
        r: Rect,
        pane: Pane,
        focus: Pane,
        title: &str,
        accent: Color,
        rounded: bool,
    ) {
        let frame = Block::bordered().style(ink(FG));
        let frame = if rounded {
            frame.border_type(ratatui::widgets::BorderType::Rounded)
        } else {
            frame
        };
        let frame = if pane == focus {
            if rounded {
                frame.border_style(ink(accent).bold())
            } else {
                frame
                    .border_set(ratatui::symbols::border::Set {
                        horizontal_top: "━",
                        horizontal_bottom: "━",
                        top_left: "┍",
                        top_right: "┑",
                        bottom_left: "┕",
                        bottom_right: "┙",
                        ..ratatui::symbols::border::PLAIN
                    })
                    .border_style(ink(accent))
            }
        } else {
            frame.border_style(ink(EDGE))
        };
        self.f.render_widget(frame, r);
        self.hits.push((r, Focus(pane)));
        self.put(
            r.x + 2,
            r.y,
            r.width - 4,
            &format!(" [{}] {} ", pane.index() + 1, title),
            ink(if pane == focus { accent } else { FG }).bold(),
        )
    }
    fn item(&mut self, r: Rect, y: u16, s: &str, style: Style, a: impl Into<Action>) {
        let line = Rect::new(r.x + 1, y, r.width - 2, 1);
        self.f.buffer_mut().set_style(line, style);
        self.put(r.x + 2, y, r.width - 4, &clip(s, r.width - 4), style);
        self.hits.push((line, a));
    }
    // Only the diamond uses the custom color. The environment retains its
    // warning color, and the selected row keeps its background.
    fn profile_marker(&mut self, x: u16, y: u16, color: Option<ProfileColor>) {
        if let Some(ProfileColor(r, g, b)) = color {
            self.f.buffer_mut()[(x, y)].set_fg(Color::Rgb(r, g, b));
        }
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    let (w, h) = (area.width, area.height);
    f.buffer_mut().set_style(area, ink(FG));
    app.hits.clear();
    app.too_small = w < 80 || h < 24;
    if app.too_small {
        app.invalidate_controls();
        f.render_widget(
            Paragraph::new("radverk\nResize to 80 × 24 or larger").style(ink(GOLD)),
            area,
        );
        return;
    }
    let mut canvas = Canvas {
        f,
        hits: HitTargets(std::mem::take(&mut app.hits)),
    };
    let mut main = h - 3;
    if let Some(source) = app.sources.get(app.tab().target)
        && app.recovery.store.needs_choice(&source.profile.id)
    {
        main -= 2;
        let name = clip(&display_text(&source.profile.name), w - 70);
        canvas.button(
            0,
            main,
            &format!(" Auto-copy SQL for {name}?  Ctrl+P → Restore previous workspace "),
            ink(CYAN),
            RestoreWorkspace,
        );
        canvas.put(
            1,
            main + 1,
            w - 2,
            "Off until enabled. Local plain text every 30s. Recent edits can be lost.",
            ink(GOLD),
        );
    }
    app.arrange(Rect::new(0, 0, w, main));
    use crate::settings::Item;
    let accent = if app.appearance(Item::Accent) {
        CYAN
    } else {
        FOCUS
    };
    let rounded = app.appearance(Item::Corners);
    for pane in Pane::ALL {
        let area = app.panels[pane.index()];
        if !area.is_empty() {
            let title = match pane {
                Pane::Connections => "Connections",
                Pane::Objects if app.databases.is_some() => "Databases",
                Pane::Objects => "Objects",
                Pane::Queries => "Queries",
                Pane::Editor => "Query",
                Pane::Results => "Results",
            };
            canvas.panel(area, pane, app.focus, title, accent, rounded);
        }
    }
    let [connections, objects, queries, editor, results] = app.panels;
    if !app.maximized {
        canvas.split_handles(app);
    }
    if !connections.is_empty() {
        canvas.connections(app, connections);
    }
    if !objects.is_empty() {
        canvas.objects(app, objects);
    }
    if !queries.is_empty() {
        canvas.queries(app, queries);
    }
    // Do not echo :setvar literals behind a masked review.
    let masked = matches!(&app.dialog, Some(Dialog::Approve(p)) if p.script.is_some() && !p.inspector.revealed);
    if !editor.is_empty() && !masked {
        canvas.editor(app);
    }
    if !results.is_empty() {
        canvas.results(app);
    }
    canvas.footer(app, Rect::new(0, h - 3, w, 3));
    canvas.popup(app, area);
    app.hits = canvas.hits.0;
    let paper = app.light_theme();
    let contrast = app.appearance(Item::Contrast);
    if paper || contrast {
        let map = |color| match (contrast, color) {
            (true, BG) => {
                if paper {
                    Color::White
                } else {
                    Color::Black
                }
            }
            (true, FG | DIM | EDGE | LINE) => {
                if paper {
                    Color::Black
                } else {
                    Color::White
                }
            }
            _ if paper => light(color),
            _ => color,
        };
        for cell in &mut f.buffer_mut().content {
            cell.fg = map(cell.fg);
            cell.bg = map(cell.bg);
        }
    }
}

// Apply after all overlays so syntax, data grids and modal dialogs switch together.
fn light(color: Color) -> Color {
    match color {
        BG => Color::Rgb(249, 250, 253),
        FG => Color::Rgb(24, 33, 45),
        DIM => Color::Rgb(75, 90, 110),
        MINT => Color::Rgb(0, 94, 63),
        CYAN => Color::Rgb(0, 76, 121),
        RED => Color::Rgb(170, 19, 34),
        GOLD => Color::Rgb(120, 74, 0),
        Color::Rgb(r, g, b) => {
            let invert = |x: u8| {
                x.saturating_add(255 - r.max(g).max(b))
                    .saturating_sub(r.min(g).min(b))
            };
            Color::Rgb(invert(r), invert(g), invert(b))
        }
        _ => color,
    }
}
