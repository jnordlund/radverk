//! Only a reviewed, target-bound leaf can leave this dialog.
use super::{
    Action::{self, *},
    App, Dialog, Form, HOST, Job, PIN, PORT, Panel, ServerCertificate, TRUST, start,
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers as Mods};
use radverk::storage::CertificateInfo;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Copy,
    Tree,
    Compare,
    Edit,
    Next,
    Previous,
}

pub struct Inspection {
    parent: Box<Panel>,
    pub target: String,
    pub current: Option<ServerCertificate>,
    pub candidate: Option<CertificateInfo>,
    pub previous: Option<CertificateInfo>,
    pub compare: bool,
    pub expected: String,
    pub message: &'static str,
    pub tree: bool,
    pub affected: Vec<String>,
    pub index: usize,
    pub job: Option<Job<(CertificateInfo, Option<CertificateInfo>)>>,
}
impl Form {
    pub(super) fn pin_target(&self) -> (radverk::storage::Environment, String, String) {
        (
            self.environment,
            self.fields[HOST].clone(),
            self.fields[PORT].clone(),
        )
    }
    fn target_label(&self) -> String {
        format!(
            "{} · {} · {}",
            self.environment, self.fields[HOST], self.fields[PORT]
        )
    }
    pub(super) fn needs_inspection(&self) -> bool {
        self.pin
            .as_ref()
            .is_none_or(|pin| pin.path != self.fields[PIN])
            || self
                .verified_target
                .as_ref()
                .is_some_and(|t| *t != self.pin_target())
    }
}
impl Inspection {
    pub fn tick(&mut self) {
        if let Some(result) = crate::workspace::poll(&mut self.job) {
            match result {
                Ok((info, previous)) => {
                    self.previous = previous;
                    self.message = if self.current.as_ref() == Some(&info.pin) {
                        "Matches saved pin. Edit the file path to rotate."
                    } else {
                        "Compare with a SHA-256 obtained from your administrator."
                    };
                    self.candidate = Some(info);
                }
                Err(radverk::storage::Error::Io { operation, .. }) => self.message = operation,
                Err(e) => self.message = e.message(),
            }
        }
    }
    pub fn paste(&mut self, input: &str) {
        let s: String = input
            .chars()
            .filter(|c| !c.is_ascii_whitespace() && *c != ':')
            .collect();
        if s.len() + self.expected.len() <= 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
            self.expected.push_str(&s.to_ascii_lowercase());
        } else {
            self.message = "Use 64 hexadecimal digits. Ctrl+U clears the field.";
        }
    }
    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use Command::*;
        Some(match k.code {
            Esc => Dismiss,
            Enter => Confirm,
            F(4) => Certificate(Edit),
            F(2) => Certificate(Tree),
            F(3) => Certificate(Compare),
            Left => Certificate(Previous),
            Right => Certificate(Next),
            Char('y') => Certificate(Copy),
            Char('u') if k.modifiers == Mods::CONTROL => {
                self.expected.clear();
                return None;
            }
            Backspace => {
                self.expected.pop();
                return None;
            }
            Char(c) if c.is_ascii_hexdigit() && (k.modifiers - Mods::SHIFT).is_empty() => {
                self.paste(&c.to_string());
                return None;
            }
            _ => return None,
        })
    }
}
impl App {
    pub(super) fn inspect_pin(&mut self) {
        let Some(Dialog::Profiles(parent)) = self.dialog.take() else {
            return;
        };
        let f = parent.form.as_ref().unwrap();
        let current = f
            .original
            .as_ref()
            .and_then(|p| p.server_certificate.clone());
        let path = f.fields[PIN].clone();
        let affected = parent
            .profiles
            .iter()
            .filter(|p| {
                p.server_certificate.as_ref().is_some_and(|pin| {
                    pin.path == path || current.as_ref().is_some_and(|old| old.sha256 == pin.sha256)
                })
            })
            .map(|p| {
                format!(
                    "{} · Agent access {}",
                    p.name,
                    parent
                        .grants
                        .as_ref()
                        .map_or("unknown", |g| g.get(&p.id).copied().unwrap_or("off"))
                )
            })
            .collect();
        let message = if path.is_empty() {
            if f.fields[TRUST] == "true" {
                "Certificate verification disabled. Restore verification before pinning."
            } else {
                "System verification. Use F4 to enter an independently obtained leaf."
            }
        } else {
            "Reading public certificate…"
        };
        self.dialog = Some(Dialog::Certificate(Box::new(Inspection {
            target: f.target_label(),
            current: current.clone(),
            compare: false,
            previous: None,
            job: (!path.is_empty()).then(|| {
                start(move || {
                    let info = ServerCertificate::inspect(&path)?;
                    let previous =
                        current
                            .filter(|old| old.path != info.pin.path)
                            .and_then(|old| {
                                ServerCertificate::inspect(&old.path)
                                    .ok()
                                    .filter(|v| v.pin == old)
                            });
                    Ok((info, previous))
                })
            }),
            parent,
            candidate: None,
            expected: String::new(),
            message,
            tree: false,
            affected,
            index: 0,
        })));
    }
    pub fn certificate_action(&mut self, action: Action) {
        use Command::*;
        let Some(Dialog::Certificate(p)) = &mut self.dialog else {
            return;
        };
        match action {
            Certificate(Copy) => {
                if let Some(c) = &p.candidate {
                    let digest = c.pin.sha256.clone();
                    self.copy_name(digest)
                }
                return;
            }
            Certificate(Compare) if p.previous.is_some() => {
                p.compare = !p.compare;
                return;
            }
            Certificate(Tree) => {
                p.tree = !p.tree;
                return;
            }
            Certificate(Next | Previous) => {
                p.index = p
                    .index
                    .saturating_add_signed(if action == Certificate(Next) { 1 } else { -1 })
                    .min(p.affected.len().saturating_sub(1));
                return;
            }
            Confirm => {
                let Some(info) = &p.candidate else { return };
                if p.expected != info.pin.sha256 {
                    p.message =
                        "Fingerprint mismatch. Verify the file and target before continuing.";
                    return;
                }
                let f = p.parent.form.as_mut().unwrap();
                f.verified_target = Some(f.pin_target());
                f.pin = Some(info.pin.clone());
                f.fields[PIN] = info.pin.path.clone();
                f.fields[TRUST] = "false".into();
                p.parent.message =
                    "Pin verified. Review the profile before saving. Test with Ctrl+T.";
                p.parent.error = false;
            }
            Dismiss | Certificate(Edit) => {}
            _ => return,
        }
        let Some(Dialog::Certificate(mut p)) = self.dialog.take() else {
            return;
        };
        if action == Certificate(Edit) {
            let f = p.parent.form.as_mut().unwrap();
            f.advanced = true;
            f.limits = false;
            f.hide_tls = false;
            f.field = PIN;
            p.parent.message = "Enter a PEM or DER file path. Press Ctrl+K to inspect.";
        }
        self.dialog = Some(Dialog::Profiles(p.parent));
    }
}
