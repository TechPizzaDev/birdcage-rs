pub mod symbols;
mod transfer;
pub use transfer::StorageTransfer;

use std::marker::PhantomData;

use interner::{BackendError, Interner};
use mem_dbg::MemSize;
use serde::{Deserialize, Serialize};
use simd_json::TryTypeError;

use crate::mitm::storage::symbols::{
    Authority, Id, MimeType, Path, Query, SymbolResult, SymbolType, UserAgent,
};

pub trait StorageField<T: SymbolType> {
    fn field(&self) -> &SymbolInterner<T>;

    fn field_mut(&mut self) -> &mut SymbolInterner<T>;
}

#[derive(Default, MemSize, Serialize, Deserialize)]
pub struct Storage {
    pub id: SymbolInterner<Id>,
    pub authority: SymbolInterner<Authority>,
    pub path: SymbolInterner<Path>,
    pub query: SymbolInterner<Query>,
    pub user_agent: SymbolInterner<UserAgent>,
    pub mime_type: SymbolInterner<MimeType>,
}
impl Storage {
    pub fn try_intern_with_hash<'a, T: SymbolType>(
        &'a mut self,
        value: T::Value<'a>,
        hash: Option<u64>,
    ) -> SymbolResult<Option<T>, T::Value<'a>>
    where
        Self: StorageField<T>,
    {
        T::try_intern(value, hash, &mut self.field_mut().0)
    }

    pub fn try_intern<'a, T: SymbolType>(
        &'a mut self,
        value: T::Value<'a>,
    ) -> SymbolResult<Option<T>, T::Value<'a>>
    where
        Self: StorageField<T>,
    {
        self.try_intern_with_hash(value, None)
    }

    #[inline]
    pub fn intern<'a, T: SymbolType>(
        &'a mut self,
        value: T::Value<'a>,
    ) -> Result<Option<T>, StorageError>
    where
        Self: StorageField<T>,
    {
        match self.try_intern(value) {
            SymbolResult::Ok { key } => Ok(key),
            SymbolResult::Occupied { key, .. } => Ok(key),
            SymbolResult::Err { inner, .. } => Err(inner),
        }
    }

    pub fn resolve<'a, T: SymbolType>(&'a self, symbol: &T) -> Option<T::Value<'a>>
    where
        Self: StorageField<T>,
    {
        T::resolve(symbol, &self.field().0)
    }

    pub fn resolve_with_hash<'a, T: SymbolType>(
        &'a self,
        symbol: &T,
    ) -> (Option<T::Value<'a>>, Option<u64>)
    where
        Self: StorageField<T>,
    {
        T::resolve_with_hash(symbol, &self.field().0)
    }
}

#[derive(MemSize, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SymbolInterner<T: SymbolType>(pub T::Storage, PhantomData<T>);
impl<T: SymbolType> Default for SymbolInterner<T>
where
    T::Storage: Default,
{
    fn default() -> Self {
        Self(Default::default(), Default::default())
    }
}
impl<T: SymbolType> SymbolInterner<T> {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[derive(Debug)]
pub enum StorageError {
    Backend(BackendError),
    Type(TryTypeError),
    MissingSource,
}
impl From<BackendError> for StorageError {
    fn from(value: BackendError) -> Self {
        StorageError::Backend(value)
    }
}
impl From<TryTypeError> for StorageError {
    fn from(value: TryTypeError) -> Self {
        StorageError::Type(value)
    }
}
