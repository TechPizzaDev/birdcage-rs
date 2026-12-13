use std::{collections::BTreeMap, ops::AddAssign, time::Duration};

use arrow::array::RecordBatch;
use simd_json::{Buffers, Tape};

use crate::{
    io::DirBalancer,
    mitm::{
        Exchange, Request, Response,
        storage::{Storage, StorageError, StorageTransfer, symbols::Id},
    },
};

#[derive(Debug, Default)]
pub struct IngestHttpTiming {
    pub open: Duration,
    pub read: Duration,
    pub json: Duration,
    pub arrow: Duration,
    pub parse: Duration,
}
impl<'a> AddAssign<&'a IngestHttpTiming> for IngestHttpTiming {
    fn add_assign(&mut self, rhs: &'a Self) {
        self.open += rhs.open;
        self.read += rhs.read;
        self.json += rhs.json;
        self.arrow += rhs.arrow;
        self.parse += rhs.parse;
    }
}

#[derive(Debug)]
pub struct IngestGroup<T> {
    pub list: Vec<T>,
    pub total_byte_len: u64,
    pub timing: IngestHttpTiming,
}
impl<T> Default for IngestGroup<T> {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            total_byte_len: 0,
            timing: IngestHttpTiming::default(),
        }
    }
}
impl<T: StorageTransfer> IngestGroup<T> {
    pub fn append_at(
        &mut self,
        other: &Self,
        src: &Storage,
        dst: &mut Storage,
    ) -> Result<(), StorageError> {
        self.list.reserve(other.list.len());
        for item in &other.list {
            self.list.push(item.intern_at(src, dst)?);
        }
        self.total_byte_len += other.total_byte_len;
        self.timing += &other.timing;
        Ok(())
    }
}

pub struct IngestState {
    pub task_id: u64,
    pub dir_balancer: DirBalancer,
    pub discovery_timing: Duration,

    pub storage: Storage,
    pub file_buf: Vec<u8>,
    pub buffers: Buffers,
    pub tape: Option<Tape<'static>>,

    pub pair_id: BTreeMap<Id, usize>,
    pub req: IngestGroup<Request>,
    pub resp: IngestGroup<Option<Response>>,

    pub xchg_id: BTreeMap<Id, usize>,
    pub xchg: IngestGroup<Exchange>,

    pub json_decoder: arrow_json::reader::Decoder,
    pub json_batches: Vec<RecordBatch>,
}
impl IngestState {
    pub fn new(
        task_id: u64,
        dir_balancer: DirBalancer,
        json_decoder: arrow_json::reader::Decoder,
    ) -> Self {
        Self {
            task_id,
            dir_balancer,

            storage: Storage::default(),
            file_buf: Vec::with_capacity(1024 * 4),
            buffers: Buffers::new(1024 * 4),
            tape: None,

            discovery_timing: Duration::ZERO,

            pair_id: BTreeMap::new(),
            req: IngestGroup::default(),
            resp: IngestGroup::default(),

            xchg_id: BTreeMap::new(),
            xchg: IngestGroup::default(),

            json_decoder,
            json_batches: Vec::new(),
        }
    }

    pub fn append(&mut self, state: &IngestState) -> Result<(), StorageError> {
        let src = &state.storage;
        let dst = &mut self.storage;

        self.discovery_timing += state.discovery_timing;

        self.req.append_at(&state.req, src, dst)?;
        self.resp.append_at(&state.resp, src, dst)?;
        self.xchg.append_at(&state.xchg, src, dst)?;

        for (id, &xchg) in state.xchg_id.iter() {
            let dst_id = id.intern_at(src, dst)?;

            let index = self.xchg.list.len();
            self.xchg.list.push(state.xchg.list[xchg].clone());
            self.xchg_id.insert(dst_id, index);
        }

        self.json_batches.extend(state.json_batches.iter().cloned());

        Ok(())
    }
}
