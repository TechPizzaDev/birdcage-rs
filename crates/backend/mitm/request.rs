use std::str::FromStr;

use simd_json::{
    derived::ValueTryAsScalar,
    tape::{Array, Object, Value},
};

use crate::{
    mitm::{
        TimeRange,
        storage::symbols::{Authority, Id, MimeType, Uri, UserAgent},
        storage::{Storage, StorageError, StorageTransfer},
    },
    net::{Scheme, http::Protocol},
    utils::json::into_str,
};

#[derive(Clone)]
pub struct Request {
    id: Id,
    time: TimeRange,
    protocol: Protocol,
    headers: RequestHeaders,
    uri: Uri,
}
impl Request {
    #[inline(never)]
    pub fn from_object(
        id: Id,
        object: &Object<'_, '_>,
        storage: &mut Storage,
    ) -> Result<Self, StorageError> {
        let mut http_version = "";
        let mut method = "";
        let mut scheme = "";
        let mut host = "";
        let mut authority = "";
        let mut port = 0;
        let mut path = "";
        let mut headers = Value::null();
        let mut timestamp_start = 0.0;
        let mut timestamp_end = 0.0;

        for (key, val) in object.iter() {
            match key {
                "http_version" => http_version = into_str(val)?,
                "method" => method = into_str(val)?,
                "scheme" => scheme = into_str(val)?,
                "host" => host = into_str(val)?,
                "authority" => authority = into_str(val)?,
                "port" => port = val.try_as_u16()?,
                "path" => path = into_str(val)?,
                "headers" => headers = val,
                "timestamp_start" => timestamp_start = val.try_as_f64()?,
                "timestamp_end" => timestamp_end = val.try_as_f64()?,
                _ => (),
            }
        }

        let scheme = Scheme::from_str(scheme)?;
        let authority = Authority::from_authority_or_host(&scheme, authority, host, port, storage)?;
        Ok(Self {
            id,
            time: TimeRange::from_posix_secs_f64(timestamp_start, timestamp_end)?,
            protocol: Protocol::from_http_request(http_version, method)?,
            uri: Uri::from_path(authority, path, storage)?,
            headers: RequestHeaders::from_array(headers.try_as_array()?, storage)?,
        })
    }
}
impl StorageTransfer for Request {
    fn intern_at(&self, src: &Storage, dst: &mut Storage) -> Result<Self, StorageError> {
        Ok(Self {
            id: self.id.intern_at(src, dst)?,
            time: self.time.clone(),
            protocol: self.protocol.clone(),
            uri: self.uri.intern_at(src, dst)?,
            headers: self.headers.intern_at(src, dst)?,
        })
    }
}

#[derive(Clone, Default)]
pub struct RequestHeaders {
    content_type: Option<MimeType>,
    user_agent: Option<UserAgent>,
}
impl RequestHeaders {
    #[inline(never)]
    pub fn from_array(array: Array<'_, '_>, storage: &mut Storage) -> Result<Self, StorageError> {
        let mut content_type = "";
        let mut user_agent = "";

        for array in array.iter().filter_map(|item| item.as_array()) {
            match (array.get(0).map(into_str).transpose()?, array.get(1)) {
                (Some(key), Some(val)) => {
                    if key.eq_ignore_ascii_case("content-type") {
                        content_type = into_str(val)?;
                    } else if key.eq_ignore_ascii_case("user-agent") {
                        user_agent = into_str(val)?;
                    }
                }
                _ => (),
            };
        }

        Ok(Self {
            content_type: storage.intern(content_type)?,
            user_agent: storage.intern(user_agent)?,
        })
    }
}
impl StorageTransfer for RequestHeaders {
    fn intern_at(&self, src: &Storage, dst: &mut Storage) -> Result<Self, StorageError> {
        Ok(Self {
            content_type: self.content_type.intern_at(src, dst)?,
            user_agent: self.user_agent.intern_at(src, dst)?,
        })
    }
}
