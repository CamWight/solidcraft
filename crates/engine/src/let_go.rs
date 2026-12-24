//! What a sheet lets go of, held until it is dropped somewhere that may take its time (#35960).
//! The bodies prepared for a large design's views are many small buffers, so dropping them is
//! long work, which the window must not wait for.

/// Things let go of, still held. Dropping this frees them, on the thread that drops it.
#[derive(Default)]
pub struct LetGo(Vec<Box<dyn Send + Sync>>);

impl LetGo {
    /// Holds each of `gone`: an `Option`, a drained range or a whole store.
    pub fn hold<T: Send + Sync + 'static>(&mut self, gone: impl IntoIterator<Item = T>) {
        let gone: Vec<T> = gone.into_iter().collect();
        if !gone.is_empty() {
            self.0.push(Box::new(gone));
        }
    }

    /// Holds what `other` holds too.
    pub(crate) fn append(&mut self, mut other: LetGo) {
        self.0.append(&mut other.0);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Sends the thread it is dropped on, for tests of where a store is freed.
#[cfg(test)]
pub(crate) struct DropMark(pub std::sync::mpsc::Sender<std::thread::ThreadId>);

#[cfg(test)]
impl Drop for DropMark {
    fn drop(&mut self) {
        let _ = self.0.send(std::thread::current().id());
    }
}
