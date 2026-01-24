use std::{num::NonZeroU16, str::FromStr};

use simd_json::{ExtendedValueType, TryTypeError, ValueType};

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

#[derive(Clone, Copy, Debug)]
pub struct StatusCode(NonZeroU16);
impl StatusCode {
    #[inline]
    pub const fn as_u16(&self) -> u16 {
        self.0.get()
    }

    /// Check if status is within 100-199.
    #[inline]
    pub fn is_info(&self) -> bool {
        (100..200).contains(&self.as_u16())
    }

    /// Check if status is within 200-299.
    #[inline]
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.as_u16())
    }

    /// Check if status is within 300-399.
    #[inline]
    pub fn is_redirection(&self) -> bool {
        (300..400).contains(&self.as_u16())
    }

    /// Check if status is within 400-499.
    #[inline]
    pub fn is_client_error(&self) -> bool {
        (400..500).contains(&self.as_u16())
    }

    /// Check if status is within 500-599.
    #[inline]
    pub fn is_server_error(&self) -> bool {
        (500..600).contains(&self.as_u16())
    }

    #[inline]
    const fn type_error(got: ValueType) -> TryTypeError {
        TryTypeError {
            expected: ValueType::Custom("http_status"),
            got,
        }
    }
}
impl TryFrom<u16> for StatusCode {
    type Error = TryTypeError;

    fn try_from(src: u16) -> Result<StatusCode, Self::Error> {
        Some(src)
            .filter(|i| (100..1000).contains(i))
            .and_then(NonZeroU16::new)
            .map(StatusCode)
            .ok_or(Self::type_error(ValueType::Extended(
                ExtendedValueType::U16,
            )))
    }
}
impl TryFrom<&[u8]> for StatusCode {
    type Error = TryTypeError;

    fn try_from(src: &[u8]) -> Result<StatusCode, Self::Error> {
        if src.len() != 3 {
            return Err(Self::type_error(ValueType::String));
        }
        let a = src[0].wrapping_sub(b'0') as u16;
        let b = src[1].wrapping_sub(b'0') as u16;
        let c = src[2].wrapping_sub(b'0') as u16;

        if a == 0 || a > 9 || b > 9 || c > 9 {
            return Err(Self::type_error(ValueType::String));
        }
        Self::try_from((a * 100) + (b * 10) + c)
    }
}
impl FromStr for StatusCode {
    type Err = TryTypeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::try_from(s.as_bytes())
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
