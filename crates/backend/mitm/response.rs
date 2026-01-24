use simd_json::{
    base::ValueIntoArray,
    derived::ValueTryAsScalar,
    tape::{Array, Object, Value},
};

use crate::{
    mitm::{
        TimeRange,
        storage::{
            Storage, StorageError, StorageTransfer,
            symbols::{Id, MimeType},
        },
    },
    net::http::{ContentLength, Protocol, StatusCode},
    utils::json::{into_str, parse_some_u64},
};

#[derive(Clone)]
pub struct Response {
    pub id: Id,
    pub time: TimeRange,
    pub protocol: Protocol,
    pub headers: ResponseHeaders,
    pub status: StatusCode,
}
impl Response {
    #[inline(never)]
    pub fn from_object(
        id: Id,
        object: &Object<'_, '_>,
        storage: &mut Storage,
    ) -> Result<Self, StorageError> {
        let mut http_version = "";
        let mut headers = Value::null();
        let mut timestamp_start = 0.0;
        let mut timestamp_end = 0.0;
        let mut status_code = 0;

        for (key, val) in object.iter() {
            match key {
                "http_version" => http_version = into_str(val)?,
                "headers" => headers = val,
                "timestamp_start" => timestamp_start = val.try_as_f64()?,
                "timestamp_end" => timestamp_end = val.try_as_f64()?,
                "status_code" => status_code = val.try_as_u16()?,
                _ => (),
            }
        }

        Ok(Self {
            id,
            time: TimeRange::from_posix_secs_f64(timestamp_start, timestamp_end)?,
            protocol: Protocol::from_http(http_version)?,
            headers: ResponseHeaders::from_array(headers.try_as_array()?, storage)?,
            status: StatusCode::try_from(status_code)?,
        })
    }
}
impl StorageTransfer for Response {
    fn intern_at(&self, src: &Storage, dst: &mut Storage) -> Result<Self, StorageError> {
        Ok(Self {
            id: self.id.intern_at(src, dst)?,
            time: self.time.clone(),
            protocol: self.protocol.clone(),
            headers: self.headers.intern_at(src, dst)?,
            status: self.status.clone(),
        })
    }
}

#[derive(Clone, Default)]
pub struct ResponseHeaders {
    pub content_type: Option<MimeType>,
    pub content_length: ContentLength,
}
impl ResponseHeaders {
    #[inline(never)]
    pub fn from_array(array: Array<'_, '_>, storage: &mut Storage) -> Result<Self, StorageError> {
        let mut content_type = "";
        let mut content_length = Value::null();

        for array in array.iter().filter_map(Value::into_array) {
            match (array.get(0).map(into_str).transpose()?, array.get(1)) {
                (Some(key), Some(val)) => {
                    if key.eq_ignore_ascii_case("content-type") {
                        content_type = into_str(val)?;
                    } else if key.eq_ignore_ascii_case("content-length") {
                        content_length = val;
                    }
                }
                _ => (),
            }
        }

        Ok(Self {
            content_length: parse_some_u64(content_length).map(ContentLength::from)?,
            content_type: storage.intern(content_type)?,
        })
    }
}
impl StorageTransfer for ResponseHeaders {
    fn intern_at(&self, src: &Storage, dst: &mut Storage) -> Result<Self, StorageError> {
        Ok(Self {
            content_type: self.content_type.intern_at(src, dst)?,
            content_length: self.content_length.clone(),
        })
    }
}
