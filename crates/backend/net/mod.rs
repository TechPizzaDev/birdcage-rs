pub mod http;

use std::str::FromStr;

use simd_json::{TryTypeError, ValueType};

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Scheme {
    Blob,
    Data,
    File,
    Ftp,
    Http,
    Https,
    JavaScript,
    MailTo,
    Ssh,
    Git,
    Telephone,
    UniformResourceName,
    ViewSource,
    WebSocket,
    WebSocketSecure,
}
impl Scheme {
    pub fn default_port(&self) -> Option<u16> {
        match self {
            Self::Http => Some(80),
            Self::Https => Some(443),
            Self::Ftp => Some(21),
            Self::Ssh => Some(22),
            Self::Git => Some(9418),
            _ => None,
        }
    }
}
impl FromStr for Scheme {
    type Err = TryTypeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s == "http" {
            return Ok(Scheme::Http);
        }
        if s == "https" {
            return Ok(Scheme::Https);
        }
        return uncommon(s);

        #[cold]
        fn uncommon(s: &str) -> Result<Scheme, TryTypeError> {
            if s.eq_ignore_ascii_case("http") {
                return Ok(Scheme::Http);
            }
            if s.eq_ignore_ascii_case("https") {
                return Ok(Scheme::Https);
            }

            if s.eq_ignore_ascii_case("ftp") {
                return Ok(Scheme::Ftp);
            }
            if s.eq_ignore_ascii_case("ssh") {
                return Ok(Scheme::Ssh);
            }
            if s.eq_ignore_ascii_case("git") {
                return Ok(Scheme::Git);
            }
            return Err(TryTypeError {
                expected: ValueType::Custom("uri_scheme"),
                got: ValueType::String,
            });
        }
    }
}
