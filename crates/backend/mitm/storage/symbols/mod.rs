mod id;
mod result;
mod uri;

pub use id::Id;
pub use result::SymbolResult;
pub use uri::Uri;

use interner::{
    Interner, StrInterner,
    symbol::{SymbolU16, SymbolU32},
};
use mem_dbg::MemSize;

use crate::{
    mitm::storage::{Storage, StorageError, StorageField, SymbolInterner},
    net::Scheme,
};

pub trait SymbolType: 'static + Sized {
    type Storage: Interner;

    type Value<'a>
    where
        Self: 'a;

    fn try_intern<'a>(
        value: Self::Value<'a>,
        hash: Option<u64>,
        storage: &'a mut Self::Storage,
    ) -> SymbolResult<Option<Self>, Self::Value<'a>>;

    fn resolve<'a>(symbol: &Self, storage: &'a Self::Storage) -> Option<Self::Value<'a>>;

    fn resolve_hash<'a>(
        symbol: &Self,
        storage: &'a Self::Storage,
    ) -> (Option<Self::Value<'a>>, Option<u64>);

    fn iter<'a>(storage: &'a Self::Storage) -> impl Iterator<Item = (Self, Self::Value<'a>)>;
}

macro_rules! define_storage_symbol {
    ($field: ident, $item: ident, $inner: ty) => {
        #[derive(Clone, Eq, Hash, MemSize, PartialEq)]
        pub struct $item($inner);

        impl SymbolType for $item {
            type Storage = StrInterner<$inner>;
            type Value<'a> = &'a str;

            fn try_intern<'a>(
                value: Self::Value<'a>,
                hash: Option<u64>,
                storage: &'a mut Self::Storage,
            ) -> SymbolResult<Option<Self>, Self::Value<'a>> {
                if value.is_empty() {
                    return SymbolResult::Ok { key: None };
                }
                SymbolResult::from(
                    storage
                        .intern(value, hash)
                        .map_key(Self)
                        .map_key(Option::Some),
                )
            }

            fn resolve_hash<'a>(
                symbol: &Self,
                storage: &'a Self::Storage,
            ) -> (Option<Self::Value<'a>>, Option<u64>) {
                storage.resolve_hash(symbol.0)
            }

            fn resolve<'a>(symbol: &Self, storage: &'a Self::Storage) -> Option<Self::Value<'a>> {
                storage.resolve(symbol.0)
            }

            fn iter<'a>(
                storage: &'a Self::Storage,
            ) -> impl Iterator<Item = (Self, Self::Value<'a>)> {
                storage.iter().map(|(symbol, value)| (Self(symbol), value))
            }
        }

        impl StorageField<$item> for Storage {
            fn field(&self) -> &SymbolInterner<$item> {
                &self.$field
            }

            fn field_mut(&mut self) -> &mut SymbolInterner<$item> {
                &mut self.$field
            }
        }
    };
}

define_storage_symbol!(path, Path, SymbolU32);

define_storage_symbol!(query, Query, SymbolU32);

define_storage_symbol!(user_agent, UserAgent, SymbolU16);

define_storage_symbol!(mime_type, MimeType, SymbolU16);

define_storage_symbol!(authority, Authority, SymbolU32);
impl Authority {
    pub fn from_authority_or_host<'b>(
        scheme: &Scheme,
        authority: &str,
        host: &str,
        port: u16,
        storage: &mut Storage,
    ) -> Result<Self, StorageError> {
        if !authority.is_empty() {
            storage.intern(authority)
        } else if !host.is_empty() && scheme.default_port() == Some(port) {
            storage.intern(host)
        } else {
            storage.intern(format!("{host}:{port}").as_str())
        }
        .map(Option::unwrap)
    }
}
