use crate::{
    app::{App, Dialog, Pane},
    workspace::start,
};

impl App {
    pub(super) fn show_results(&mut self, messages: bool) {
        self.active().query.stats = None;
        self.focus(Pane::Results);
        self.active().grid.messages = messages
    }

    pub(super) fn open_columns(&mut self) {
        self.focus(Pane::Results);
        self.dialog = Some(Dialog::Columns(crate::columns::Panel {
            column: self.tab().grid.col,
            message: "",
        }));
    }

    pub(super) fn sum_selection(&mut self) {
        if !self.tab().grid.messages
            && let Some(view) = radverk::export::View::selection(&self.tab().grid)
        {
            self.dialog_scroll = 0;
            self.dialog = Some(Dialog::Summary((
                Some(start(move || view.sum())),
                "Summing selection…".into(),
            )));
        } else {
            self.notice = "Select cells in Results first.".into();
        }
    }

    pub(super) fn toggle_pin(&mut self) {
        let g = &mut self.active().grid;
        g.toggle_pin(g.col)
    }

    pub(super) fn adjust_width(&mut self, n: i16) {
        let g = &mut self.active().grid;
        let col = &mut g.cols[g.col];
        col.set_width(col.width.saturating_add_signed(n));
    }

    pub(super) fn toggle_detail(&mut self) {
        self.focus(Pane::Results);
        let g = &mut self.active().grid;
        g.detail = !g.detail && !g.visible.is_empty();
        g.scroll = None
    }

    pub(super) fn scroll_detail(&mut self, delta: isize) {
        let g = &mut self.active().grid;
        if g.detail {
            g.scroll = Some(g.scroll.unwrap_or(0).saturating_add_signed(delta));
        }
    }
}
