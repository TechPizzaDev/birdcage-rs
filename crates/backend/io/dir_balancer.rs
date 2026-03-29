use std::{collections::VecDeque, fs::ReadDir};

use crate::{
    io::{DirPath, FilePath, FsPath},
    thread::Semaphore,
};

pub struct DirBalancer {
    pub deque: VecDeque<DirPath>,
    dir: Option<ReadDir>,
    semaphore: Semaphore<DirPath>,
}
impl DirBalancer {
    pub fn new(semaphore: Semaphore<DirPath>) -> Self {
        Self {
            deque: VecDeque::new(),
            dir: None,
            semaphore,
        }
    }

    pub fn empty() -> Self {
        Self {
            deque: VecDeque::new(),
            dir: None,
            semaphore: Semaphore::empty(),
        }
    }

    // TODO: implement mode for walking depth-first instead of breadth-first.
    //       would entail pushing current self.dir onto into self.deque

    pub fn next_file(&mut self) -> Result<Option<FilePath>, std::io::Error> {
        loop {
            match self.try_read_dir_entry().transpose()? {
                Some(entry) => match DirPath::try_from(entry) {
                    Ok(dir) => {
                        // Only send dirs to queue. Sending each file is too much overhead.
                        if let Err(err) = self.semaphore.try_send(dir) {
                            self.deque.push_back(err.into_inner());
                        }
                    }
                    Err(file) => break Ok(Some(file)),
                },
                None => {
                    self.dir = match self.try_get_next_dir() {
                        Some(dir) => Some(std::fs::read_dir(dir.path())?),
                        None => break Ok(None),
                    }
                }
            }
        }
    }

    fn try_read_dir_entry(&mut self) -> Option<Result<FsPath, std::io::Error>> {
        match self.dir.as_mut().and_then(ReadDir::next) {
            Some(entry) => Some(entry.and_then(FsPath::try_from)),
            None => {
                self.dir.take();
                None
            }
        }
    }

    fn try_get_next_dir(&mut self) -> Option<DirPath> {
        match self.try_pop_queued_dir() {
            Some(dir) => Some(dir),
            None => match self.semaphore.try_recv() {
                Ok(dir) => Some(dir),
                Err(_err) => {
                    self.semaphore.disconnect();
                    None
                }
            },
        }
    }

    fn try_pop_queued_dir(&mut self) -> Option<DirPath> {
        loop {
            match self.deque.pop_back() {
                Some(dir) => {
                    // Try to push to queue again after we just finished a read_dir.
                    if let Err(err) = self.semaphore.try_send(dir) {
                        break Some(err.into_inner());
                    }
                }
                None => break None,
            }
        }
    }
}
impl Iterator for DirBalancer {
    type Item = Result<FilePath, std::io::Error>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_file().transpose()
    }
}
