use std::{ops::AddAssign, time::Duration};

use simd_json::{Buffers, Tape};

use crate::{
    io::DirBalancer,
    mitm::{
        Request, Response,
        storage::{Storage, StorageError, StorageTransfer},
    },
};

#[derive(Debug, Default)]
pub struct IngestHttpTiming {
    pub open: Duration,
    pub read: Duration,
    pub json: Duration,
    pub parse: Duration,
}
impl<'a> AddAssign<&'a IngestHttpTiming> for IngestHttpTiming {
    fn add_assign(&mut self, rhs: &'a Self) {
        self.open += rhs.open;
        self.read += rhs.read;
        self.json += rhs.json;
        self.parse += rhs.parse;
    }
}

#[derive(Debug, Default)]
pub struct IngestTiming {
    pub file_discovery: Duration,

    pub req: IngestHttpTiming,
    pub resp: IngestHttpTiming,
}
impl<'a> AddAssign<&'a IngestTiming> for IngestTiming {
    fn add_assign(&mut self, rhs: &'a Self) {
        self.file_discovery += rhs.file_discovery;

        self.req += &rhs.req;
        self.resp += &rhs.resp;
    }
}

pub struct IngestState {
    pub task_id: u64,
    pub dir_balancer: DirBalancer,

    pub storage: Storage,
    pub file_buf: Vec<u8>,
    pub buffers: Buffers,
    pub tape: Option<Tape<'static>>,

    pub timing: IngestTiming,

    pub req_total_byte_len: u64,
    pub req_list: Vec<Request>,

    pub resp_total_byte_len: u64,
    pub resp_list: Vec<Response>,
}
impl IngestState {
    pub fn new(task_id: u64, dir_balancer: DirBalancer) -> Self {
        Self {
            task_id,
            dir_balancer,

            storage: Storage::default(),
            file_buf: Vec::with_capacity(1024 * 4),
            buffers: Buffers::new(1024 * 4),
            tape: Some(Tape::null()),

            timing: IngestTiming::default(),

            req_total_byte_len: 0,
            req_list: Vec::default(),

            resp_total_byte_len: 0,
            resp_list: Vec::default(),
        }
    }

    pub fn append(&mut self, state: &IngestState) -> Result<(), StorageError> {
        let src = &state.storage;
        let dst = &mut self.storage;

        self.req_list.reserve(state.req_list.len());
        for req in &state.req_list {
            self.req_list.push(req.intern_at(src, dst)?);
        }
        self.req_total_byte_len += state.req_total_byte_len;

        self.resp_list.reserve(state.resp_list.len());
        for resp in &state.resp_list {
            self.resp_list.push(resp.intern_at(src, dst)?);
        }
        self.resp_total_byte_len += state.resp_total_byte_len;

        self.timing += &state.timing;

        Ok(())
    }
}
