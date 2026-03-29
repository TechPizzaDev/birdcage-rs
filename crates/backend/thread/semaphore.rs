use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TrySendError};

#[derive(Debug)]
pub struct Semaphore<T> {
    sender: Sender<T>,
    receiver: Receiver<T>,
    count: Option<usize>,
}
impl<T> Semaphore<T> {
    pub fn with_channel(channel: (Sender<T>, Receiver<T>)) -> Self {
        Self {
            sender: channel.0,
            receiver: channel.1,
            count: None,
        }
    }

    pub fn empty() -> Self {
        Self::with_channel(crossbeam_channel::bounded(0))
    }

    pub fn set_count(&mut self, count: Option<usize>) {
        self.count = count;
    }

    pub fn try_send(&self, item: T) -> Result<(), TrySendError<T>> {
        self.sender.try_send(item)
    }

    pub fn try_recv(&self) -> Result<T, RecvTimeoutError> {
        self.receiver.recv_semaphore(self.count)
    }

    pub fn disconnect(&self) {
        self.receiver.disconnect();
    }
}
impl<T> Clone for Semaphore<T> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
            receiver: self.receiver.clone(),
            count: self.count,
        }
    }
}
