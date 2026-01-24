use std::str::FromStr;

use simd_json::{TryTypeError, ValueType};

pub mod meta;
pub mod mitm;
pub mod request;
pub mod response;
pub mod storage;

#[derive(Clone, Copy, Default, PartialEq)]
#[repr(packed(4))]
pub struct ContentLength(u64);

impl ContentLength {
    pub const MIN: ContentLength = Self(u64::MIN);
    pub const MAX: ContentLength = Self(u64::MAX - 1);
    pub const NONE: ContentLength = Self(u64::MAX);

    pub const fn value(self) -> Option<u64> {
        match self {
            ContentLength::NONE => None,
            value => Some(value.0),
        }
    }
}
impl From<u64> for ContentLength {
    fn from(value: u64) -> Self {
        Self(value.min(Self::MAX.0))
    }
}
impl From<Option<u64>> for ContentLength {
    fn from(value: Option<u64>) -> Self {
        value.map_or(Self::NONE, Self::from)
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Protocol {
    Http {
        version: HttpVersion,
    },
    HttpRequest {
        version: HttpVersion,
        method: HttpMethod,
    },
}
impl Protocol {
    pub fn from_http(version: &str) -> Result<Self, TryTypeError> {
        HttpVersion::from_str(version).map(|version| Protocol::Http { version })
    }

    pub fn from_http_request(version: &str, method: &str) -> Result<Self, TryTypeError> {
        let version = HttpVersion::from_str(version)?;
        let method = HttpMethod::from_str(method)?;
        Ok(Protocol::HttpRequest { version, method })
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum HttpVersion {
    V1,
    V1_1,
    V2,
    V3,
}
impl FromStr for HttpVersion {
    type Err = TryTypeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "HTTP/1.0" => Self::V1,
            "HTTP/1.1" => Self::V1_1,
            "HTTP/2.0" => Self::V2,
            "HTTP/3.0" => Self::V3,
            _ => {
                return Err(TryTypeError {
                    expected: ValueType::Custom("http_version"),
                    got: ValueType::String,
                });
            }
        })
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum HttpMethod {
    Options,
    Get,
    Post,
    Put,
    Delete,
    Head,
    Trace,
    Connect,
    Patch,
}
impl FromStr for HttpMethod {
    type Err = TryTypeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "GET" => HttpMethod::Get,
            "PUT" => HttpMethod::Put,
            "POST" => HttpMethod::Post,
            "HEAD" => HttpMethod::Head,
            "OPTIONS" => HttpMethod::Options,
            "DELETE" => HttpMethod::Delete,
            "TRACE" => HttpMethod::Trace,
            "CONNECT" => HttpMethod::Connect,
            "PATCH" => HttpMethod::Patch,
            _ => {
                return Err(TryTypeError {
                    expected: ValueType::Custom("http_method"),
                    got: ValueType::String,
                });
            }
        })
    }
}
