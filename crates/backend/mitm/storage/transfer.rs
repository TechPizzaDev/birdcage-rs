use crate::mitm::storage::{
    Storage, StorageError, StorageField,
    symbols::{SymbolResult, SymbolType},
};

fn try_intern_at<'a, T: SymbolType>(
    symbol: &T,
    src: &'a Storage,
    dst: &'a mut Storage,
) -> Result<SymbolResult<Option<T>, T::Value<'a>>, StorageError>
where
    Storage: StorageField<T>,
{
    let pair = src.resolve_hash(symbol);
    let value = pair.0.ok_or(StorageError::MissingSource)?;
    Ok(dst.try_intern_hash(value, pair.1))
}

pub trait StorageTransfer: Sized {
    fn intern_at(&self, src: &Storage, dst: &mut Storage) -> Result<Self, StorageError>;
}
impl<T: SymbolType> StorageTransfer for T
where
    Storage: StorageField<T>,
{
    fn intern_at(&self, src: &Storage, dst: &mut Storage) -> Result<Self, StorageError> {
        try_intern_at(self, src, dst)?
            .into_result()
            .map(Option::unwrap)
    }
}
impl<T: SymbolType> StorageTransfer for Option<T>
where
    Storage: StorageField<T>,
{
    fn intern_at(&self, src: &Storage, dst: &mut Storage) -> Result<Self, StorageError> {
        let Some(symbol) = self else {
            return Ok(None);
        };
        try_intern_at(symbol, src, dst)?.into_result()
    }
}
