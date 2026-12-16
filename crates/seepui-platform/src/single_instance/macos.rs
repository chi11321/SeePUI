//! macOS: opening the app bundle again only reopens the running copy (LaunchServices), so there is
//! nothing to claim and nothing to listen for.

pub struct Guard;

impl Guard {
    pub fn listen(&mut self, _on_show: impl Fn() + Send + 'static) {}
}

pub fn acquire() -> Option<Guard> {
    Some(Guard)
}

pub fn notify_primary_show() {}
