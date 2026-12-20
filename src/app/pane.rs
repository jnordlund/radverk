use serde::{Deserialize, Serialize};

/// Declaration order matches panel shortcuts and saved workspace indices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "usize", into = "usize")]
pub enum Pane {
    Connections,
    Objects,
    Queries,
    Editor,
    Results,
}

impl Pane {
    pub const ALL: [Self; 5] = [
        Self::Connections,
        Self::Objects,
        Self::Queries,
        Self::Editor,
        Self::Results,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn in_sidebar(self) -> bool {
        matches!(self, Self::Connections | Self::Objects | Self::Queries)
    }

    pub fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    pub fn previous(self) -> Self {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

impl From<Pane> for usize {
    fn from(pane: Pane) -> Self {
        pane.index()
    }
}

impl TryFrom<usize> for Pane {
    type Error = &'static str;

    fn try_from(index: usize) -> Result<Self, Self::Error> {
        Self::ALL
            .get(index)
            .copied()
            .ok_or("Invalid workspace panel")
    }
}
