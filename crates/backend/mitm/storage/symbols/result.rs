use interner::ValueResult;

use crate::mitm::storage::StorageError;

pub enum SymbolResult<S, V> {
    Ok { key: S },
    Occupied { value: V, key: S },
    Err { value: V, inner: StorageError },
}
impl<S, V> SymbolResult<S, V> {
    #[inline]
    pub fn into_result(self) -> Result<S, StorageError> {
        use SymbolResult::*;
        match self {
            Ok { key } => Ok(key),
            Occupied { key, .. } => Ok(key),
            Err { inner, .. } => Err(inner),
        }
    }
}
impl<S, V> From<ValueResult<S, V>> for SymbolResult<S, V> {
    #[inline]
    fn from(value: ValueResult<S, V>) -> Self {
        match value {
            ValueResult::Ok { key } => SymbolResult::Ok { key },
            ValueResult::Occupied { value, key } => SymbolResult::Occupied { value, key },
            ValueResult::Err { value, inner } => SymbolResult::Err {
                value,
                inner: StorageError::Backend(inner),
            },
        }
    }
}
