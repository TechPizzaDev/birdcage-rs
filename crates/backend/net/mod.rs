pub mod http;

use std::str::FromStr;

use simd_json::{TryTypeError, ValueType};

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Scheme {
    Http,
    Https,
    Blob,
    Data,
    File,
    Ftp,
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
            Self::Http | Self::WebSocket => Some(80),
            Self::Https | Self::WebSocketSecure => Some(443),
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

            if s.eq_ignore_ascii_case("blob") {
                return Ok(Scheme::Ftp);
            }
            if s.eq_ignore_ascii_case("data") {
                return Ok(Scheme::Ftp);
            }

            if s.eq_ignore_ascii_case("file") {
                return Ok(Scheme::Ftp);
            }
            if s.eq_ignore_ascii_case("ftp") {
                return Ok(Scheme::Ftp);
            }
            if s.eq_ignore_ascii_case("javascript") {
                return Ok(Scheme::JavaScript);
            }
            if s.eq_ignore_ascii_case("mailto") {
                return Ok(Scheme::MailTo);
            }
            if s.eq_ignore_ascii_case("ssh") {
                return Ok(Scheme::Ssh);
            }
            if s.eq_ignore_ascii_case("git") {
                return Ok(Scheme::Git);
            }
            if s.eq_ignore_ascii_case("tel") {
                return Ok(Scheme::Telephone);
            }
            if s.eq_ignore_ascii_case("uri") {
                return Ok(Scheme::UniformResourceName);
            }
            if s.eq_ignore_ascii_case("view-source") {
                return Ok(Scheme::ViewSource);
            }
            if s.eq_ignore_ascii_case("ws") {
                return Ok(Scheme::WebSocket);
            }
            if s.eq_ignore_ascii_case("wss") {
                return Ok(Scheme::WebSocketSecure);
            }

            return Err(TryTypeError {
                expected: ValueType::Custom("uri_scheme"),
                got: if s.is_empty() {
                    ValueType::Custom("empty")
                } else {
                    ValueType::String
                },
            });
        }
    }
}
