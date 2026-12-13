mod id;
mod result;
mod uri;

pub use id::Id;
pub use result::SymbolResult;
pub use uri::Uri;

use serde::{Deserialize, Serialize};

use interner::{
    Interner, StrInterner,
    symbol::{Symbol, SymbolU16, SymbolU32},
};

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

    fn resolve_with_hash<'a>(
        symbol: &Self,
        storage: &'a Self::Storage,
    ) -> (Option<Self::Value<'a>>, Option<u64>);

    fn iter<'a>(storage: &'a Self::Storage) -> impl Iterator<Item = (Self, Self::Value<'a>)>;
}

macro_rules! define_storage_symbol {
    ($field: ident, $item: ident, $inner: ty) => {
        #[derive(Clone, Eq, Hash, PartialEq, Serialize, Deserialize)]
        pub struct $item($inner);

        impl SymbolType for $item {
            type Storage = StrInterner<$inner>;
            type Value<'a> = &'a str;

            #[inline]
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

            #[inline]
            fn resolve_with_hash<'a>(
                symbol: &Self,
                storage: &'a Self::Storage,
            ) -> (Option<Self::Value<'a>>, Option<u64>) {
                storage.resolve_with_hash(symbol.0)
            }

            #[inline]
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

        impl core::fmt::Debug for $item {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_tuple(stringify!($item))
                    .field(&self.0.to_usize())
                    .finish()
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
