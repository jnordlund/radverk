//! One registration per dialog. The feature supplies the state and every route
//! through its Modal implementation. The generated matches use static dispatch.
mod approval;
pub(crate) mod input;
mod transition;

use crate::{
    app::{Action, App},
    ui::Canvas,
};
pub(crate) use approval::{Approval, ApprovalPage};
use crossterm::event::{Event, KeyEvent};
use ratatui::layout::Rect;

/// Poll local jobs in place. Workspace jobs may replace the active dialog.
/// Search depends on the refreshed catalog, and SQL tools need the current tab.
pub(crate) enum Jobs<T> {
    Idle,
    Review(fn(&T) -> &crate::query::ReviewBody),
    Local(fn(&T) -> bool, fn(&mut T)),
    Workspace(fn(&T) -> bool, fn(&mut App)),
    AfterSources(fn(&T) -> bool, fn(&mut App)),
    AfterTabs(fn(&T) -> bool, fn(&mut App)),
}

pub(crate) type ScreenKey<M> = fn(&<M as Modal>::State, &App) -> <M as Modal>::Screen;
pub(crate) type ApprovalHook<M> = fn(&mut <M as Modal>::State) -> Approval<'_>;
pub(crate) type Key<M> = fn(&mut <M as Modal>::State, KeyEvent, &mut u16) -> Option<Action>;
pub(crate) type Paste<M> = fn(&mut <M as Modal>::State, String);
pub(crate) type Wheel<M> =
    fn(&mut <M as Modal>::State, isize, Option<Action>, &mut u16) -> Option<Action>;
pub(crate) type Draw<M> = fn(&mut <M as Modal>::State, &mut Canvas, &mut App, Rect);

pub(crate) trait Modal: Sized {
    type State;
    type Screen: Eq;
    const SCREEN: ScreenKey<Self>;
    const APPROVAL: ApprovalHook<Self>;
    const JOBS: Jobs<Self::State>;
    const KEY: Key<Self>;
    const PASTE: Paste<Self>;
    const WHEEL: Wheel<Self> = |_, delta, _, scroll| {
        *scroll = scroll.saturating_add_signed(2 * delta as i16);
        None
    };
    // A panel with its own editor can consume the complete terminal event.
    const INPUT: Option<fn(&mut App, Event)> = None;
    const ACTION: Actions<Self::State> = Actions::Local(|_, action| ModalOutcome::prompt(action));
    const SUBMIT: fn(&mut App, Self::State) = |_, _| {};
    const DRAW: Draw<Self>;
}

macro_rules! dialogs {
    ($( $(#[$attr:meta])* $name:ident ),* $(,)?) => {
        // Distinct marker types let dialogs share a payload type (e.g. String)
        // without sharing any handlers or storing a vtable in the dialog.
        pub(crate) mod kind {
            $( $(#[$attr])* pub(crate) struct $name; )*
        }

        pub enum Dialog {
            $( $(#[$attr])* $name(<kind::$name as Modal>::State), )*
        }

        #[derive(PartialEq, Eq)]
        enum Screen {
            $( $(#[$attr])* $name(<kind::$name as Modal>::Screen), )*
        }

        // Works with borrowed, mutably borrowed and owned payloads.
        macro_rules! route {
            ($dialog:expr, |$modal:ident, $state:ident| $body:expr) => {
                match $dialog {
                    $( $(#[$attr])* Dialog::$name($state) => {
                        type $modal = kind::$name;
                        $body
                    }, )*
                }
            };
        }

        impl Dialog {
            fn screen(&self, app: &App) -> Screen {
                match self {
                    $( $(#[$attr])* Dialog::$name(p) => Screen::$name((kind::$name::SCREEN)(p, app)), )*
                }
            }
        }
    };
}

dialogs! {
    Sidebar, Agents, ChangePassword, Certificate, Identity,
    Password,
    About,Jobs,Settings,Layout, TargetDetails, Docker, Profiles, Transactions, Columns, Compare, Summary, Tools, Project,
    NewCsv, Designer, Schema, Inspection, Procedure, Store, Profiler, Sql, SqlReview, Sqlcmd, SqlcmdError, Syntax, Scripts,
    Database, Cell, Insert, Csv, PreparingDelete, RowWrite, Write, Palette, Library,
    QuickMenu, Plan, Quick, Help, Export, Checking, Overwrite, Conflict, Recovery, History, Prod, Approve,
    FindField, Filter, Relations, Server, FindDatabase, Objects, Metadata, Path, Discard,
}

mod dispatch;
pub(crate) use dispatch::{Actions, ModalOutcome};

impl Dialog {
    fn approval(&mut self) -> Approval<'_> {
        route!(self, |M, p| (M::APPROVAL)(p))
    }

    pub(crate) fn busy(&self) -> bool {
        route!(self, |M, p| match M::JOBS {
            Jobs::Idle => false,
            Jobs::Review(body) => body(p).pending.is_some(),
            Jobs::Local(busy, _)
            | Jobs::Workspace(busy, _)
            | Jobs::AfterSources(busy, _)
            | Jobs::AfterTabs(busy, _) => busy(p),
        })
    }

    pub(crate) fn key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        route!(self, |M, p| (M::KEY)(p, k, scroll))
    }

    pub(crate) fn paste(&mut self, text: String) {
        route!(self, |M, p| (M::PASTE)(p, text))
    }

    pub(crate) fn wheel(
        &mut self,
        delta: isize,
        hit: Option<Action>,
        scroll: &mut u16,
    ) -> Option<Action> {
        if self.review().is_some() {
            return Some(Action::ScrollReview(2 * delta));
        }
        route!(self, |M, p| (M::WHEEL)(p, delta, hit, scroll))
    }

    pub(crate) fn input_handler(&self) -> Option<fn(&mut App, Event)> {
        route!(self, |M, _p| M::INPUT)
    }

    fn submit(self, app: &mut App) {
        route!(self, |M, p| (M::SUBMIT)(app, p))
    }

    pub(crate) fn draw(&mut self, canvas: &mut Canvas, app: &mut App, area: Rect) {
        route!(self, |M, p| (M::DRAW)(p, canvas, app, area))
    }
}

impl App {
    pub(crate) fn poll_dialog_jobs(&mut self) {
        if let Some(dialog) = &mut self.dialog {
            route!(dialog, |M, p| match M::JOBS {
                Jobs::Local(_, tick) => tick(p),
                Jobs::Workspace(_, poll) => poll(self),
                Jobs::Idle | Jobs::Review(_) | Jobs::AfterSources(..) | Jobs::AfterTabs(..) => {}
            });
        }
        // A completed job can already have a review ready to display.
        if let Some(review) = self.dialog.as_mut().and_then(Dialog::review) {
            review.tick();
        }
    }

    pub(crate) fn dialog_after_sources(&mut self) {
        if let Some(dialog) = &self.dialog {
            route!(
                dialog,
                |M, _p| if let Jobs::AfterSources(_, poll) = M::JOBS {
                    poll(self)
                }
            );
        }
    }

    pub(crate) fn dialog_after_tabs(&mut self) {
        if let Some(dialog) = &self.dialog {
            route!(dialog, |M, _p| if let Jobs::AfterTabs(_, poll) = M::JOBS {
                poll(self)
            });
        }
    }
}
