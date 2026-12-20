//! One interactive operation owns this slot. No process setting, persistence or
//! fallback to provider text. A worker can report only the first failure.
use std::sync::{Arc, OnceLock};

#[derive(Clone, Default)]
pub struct Diagnostics(Option<Arc<OnceLock<Detail>>>);

#[derive(Debug)]
pub struct Detail {
    pub provider: &'static str,
    pub stage: &'static str,
    pub code: String,
    pub next: &'static str,
}

impl Diagnostics {
    pub fn new(enabled: bool) -> Self {
        Self(enabled.then(Default::default))
    }

    pub fn enabled(&self) -> bool {
        self.0.is_some()
    }

    pub fn detail(&self) -> Option<&Detail> {
        self.0.as_ref()?.get()
    }

    pub(crate) fn record(
        &self,
        provider: &'static str,
        stage: &'static str,
        code: impl Into<String>,
        next: &'static str,
    ) {
        if let Some(slot) = &self.0 {
            slot.get_or_init(|| Detail {
                provider,
                stage,
                code: code.into(),
                next,
            });
        }
    }
}
