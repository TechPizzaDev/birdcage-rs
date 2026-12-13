pub mod storage;

pub mod exchange;
pub use exchange::Exchange;

pub mod request;
pub use request::{Request, RequestHeaders};

pub mod response;
pub use response::{Response, ResponseHeaders};

use math_utils::float::FloatToInt;
use simd_json::{TryTypeError, ValueType};

#[derive(Clone)]
#[repr(packed(4))]
pub struct TimeRange {
    start_micros: u64,
    len_secs: f32,
}
impl TimeRange {
    pub const MICROS_PER_SEC: f64 = 1_000_000.;

    pub fn from_secs_f64(start: f64, end: f64) -> Result<Self, TryTypeError> {
        Ok(Self {
            start_micros: (start * Self::MICROS_PER_SEC)
                .to_int_checked()
                .map_err(|_| TryTypeError {
                    expected: ValueType::U64,
                    got: ValueType::F64,
                })?,
            len_secs: (end - start) as f32,
        })
    }

    pub fn start_micros(&self) -> u64 {
        self.start_micros
    }

    pub fn start_secs(&self) -> f64 {
        (self.start_micros() as f64) / Self::MICROS_PER_SEC
    }

    pub fn len_micros(&self) -> u64 {
        (self.len_secs() * Self::MICROS_PER_SEC) as u64
    }

    pub fn len_secs(&self) -> f64 {
        self.len_secs as f64
    }

    pub fn len_secs_f32(&self) -> f32 {
        self.len_secs
    }

    pub fn end_micros(&self) -> u64 {
        self.start_micros().saturating_add(self.len_micros())
    }

    pub fn end_secs(&self) -> f64 {
        self.start_secs() + self.len_secs()
    }
}
