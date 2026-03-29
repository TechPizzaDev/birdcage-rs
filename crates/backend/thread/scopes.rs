use std::any::Any;

pub fn scope_map<T: FnOnce() -> U + Send, U: Send>(
    tasks: impl Iterator<Item = T>,
) -> Result<Vec<U>, Box<dyn Any + Send>> {
    std::thread::scope(|s| {
        tasks
            .map(|task| s.spawn(|| task()))
            .collect::<Vec<_>>()
            .into_iter()
            .map(std::thread::ScopedJoinHandle::join)
            .collect()
    })
}
