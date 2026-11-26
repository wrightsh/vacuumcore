//! The login dialog: a name and a password (D60). Shared by `vc-bench`
//! and `vc-operator`.
//!
//! The check runs on a worker thread, because the password hash is slow
//! on purpose and a wrong password waits besides; the screen keeps
//! updating and the dialog says "Checking…".

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use egui::{Align2, Button, Key, TextEdit, Vec2, Window};
use vc_gateway::{Authenticator, LoginError, Session};

/// What the dialog decided this frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginEvent {
    LoggedIn(Session),
    /// `user` is the name tried; never the password.
    Failed {
        user: String,
        reason: String,
    },
}

type Pending = Receiver<Result<Session, LoginError>>;

#[derive(Default)]
pub struct LoginDialog {
    open: bool,
    user: String,
    password: String,
    /// The name being checked, and where its answer arrives.
    checking: Option<(String, Pending)>,
    error: Option<String>,
}

impl LoginDialog {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
        self.error = None;
    }

    /// Close it and forget what was typed.
    pub fn close(&mut self) {
        self.open = false;
        self.user.clear();
        self.clear_password();
        self.error = None;
    }

    fn clear_password(&mut self) {
        // Overwrite the bytes before the String lets go of them.
        let mut bytes = std::mem::take(&mut self.password).into_bytes();
        bytes.fill(0);
    }

    /// A check is running.
    pub fn is_checking(&self) -> bool {
        self.checking.is_some()
    }

    /// Draw the dialog if it is open, and pick up a finished check.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        authenticator: &Arc<dyn Authenticator>,
    ) -> Option<LoginEvent> {
        let mut event = self.poll();
        if !self.open {
            return event;
        }
        let mut submit = false;
        let mut cancel = false;
        let checking = self.checking.is_some();
        Window::new("Log in")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let label = ui.label("Name");
                let name = ui
                    .add_enabled(!checking, TextEdit::singleline(&mut self.user))
                    .labelled_by(label.id);
                let mut entered = name.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let label = ui.label("Password");
                let field = ui
                    .add_enabled(
                        !checking,
                        TextEdit::singleline(&mut self.password).password(true),
                    )
                    .labelled_by(label.id);
                entered |= field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if checking {
                    ui.label("Checking…");
                }
                if let Some(error) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.horizontal(|ui| {
                    let ready = !checking && !self.user.trim().is_empty();
                    submit = ui.add_enabled(ready, Button::new("Log in")).clicked()
                        || (ready && entered);
                    cancel = ui.add_enabled(!checking, Button::new("Cancel")).clicked();
                });
            });
        if cancel {
            self.close();
        } else if submit {
            self.submit(authenticator);
        }
        event.take()
    }

    /// Start the check on its own thread.
    fn submit(&mut self, authenticator: &Arc<dyn Authenticator>) {
        let user = self.user.trim().to_owned();
        let authenticator = Arc::clone(authenticator);
        let password = std::mem::take(&mut self.password);
        let (tx, rx) = mpsc::channel();
        let name = user.clone();
        let spawned = std::thread::Builder::new()
            .name("vc-login".into())
            .spawn(move || {
                let result = authenticator.check(&name, &password);
                let mut bytes = password.into_bytes();
                bytes.fill(0);
                let _ = tx.send(result);
            });
        match spawned {
            Ok(_) => {
                self.error = None;
                self.checking = Some((user, rx));
            }
            Err(e) => self.error = Some(format!("could not start the check: {e}")),
        }
    }

    fn poll(&mut self) -> Option<LoginEvent> {
        let (user, rx) = self.checking.take()?;
        let result = match rx.try_recv() {
            Err(TryRecvError::Empty) => {
                self.checking = Some((user, rx));
                return None;
            }
            Err(TryRecvError::Disconnected) => {
                Err(LoginError::Unavailable("the check failed".into()))
            }
            Ok(result) => result,
        };
        match result {
            Ok(session) => {
                self.close();
                Some(LoginEvent::LoggedIn(session))
            }
            Err(e) => {
                let reason = e.to_string();
                self.error = Some(reason.clone());
                Some(LoginEvent::Failed { user, reason })
            }
        }
    }
}
