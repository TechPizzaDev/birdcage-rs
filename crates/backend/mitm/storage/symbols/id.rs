use interner::{
    ValueInterner,
    symbol::{Symbol, SymbolU32},
};
use mem_dbg::MemSize;
use serde::{Deserialize, Serialize};

use crate::mitm::storage::{
    Storage, StorageField, SymbolInterner,
    symbols::{SymbolResult, SymbolType},
};

#[repr(transparent)]
#[derive(Clone, Hash, Eq, PartialEq, PartialOrd, Ord, MemSize, Serialize, Deserialize)]
#[mem_size(flat)]
pub struct Id(SymbolU32);
impl SymbolType for Id {
    type Storage = ValueInterner<u128, SymbolU32>;
    type Value<'a> = u128;

    #[inline]
    fn try_intern<'a>(
        value: Self::Value<'a>,
        hash: Option<u64>,
        storage: &'a mut Self::Storage,
    ) -> SymbolResult<Option<Self>, Self::Value<'a>> {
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
        let (a, b) = storage.resolve_with_hash(symbol.0);
        (a.copied(), b)
    }

    #[inline]
    fn resolve<'a>(symbol: &Self, storage: &'a Self::Storage) -> Option<Self::Value<'a>> {
        storage.resolve(symbol.0).copied()
    }

    fn iter<'a>(storage: &'a Self::Storage) -> impl Iterator<Item = (Self, Self::Value<'a>)> {
        storage.iter().map(|(symbol, &value)| (Self(symbol), value))
    }
}
impl StorageField<Id> for Storage {
    fn field(&self) -> &SymbolInterner<Id> {
        &self.id
    }

    fn field_mut(&mut self) -> &mut SymbolInterner<Id> {
        &mut self.id
    }
}
impl std::fmt::Debug for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Id").field(&self.0.to_usize()).finish()
    }
}
