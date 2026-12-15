/// The one key an activation synthesised, waiting for its echo through the caller's own key
/// handling. Consumed by key identity, so a real press arriving before the echo is never mistaken
/// for it.
#[derive(Debug)]
pub struct ActivationEcho<K>(Option<K>);

impl<K> Default for ActivationEcho<K> {
    fn default() -> Self {
        Self(None)
    }
}

impl<K: PartialEq> ActivationEcho<K> {
    /// `key` is being sent as an activation: its echo is the next one to let through.
    pub fn arm(&mut self, key: K) {
        self.0 = Some(key);
    }

    /// Whether `key` is the pending echo, taking it when it matches.
    pub fn take(&mut self, key: &K) -> bool {
        if self.0.as_ref() == Some(key) {
            self.0 = None;
            true
        } else {
            false
        }
    }
}
