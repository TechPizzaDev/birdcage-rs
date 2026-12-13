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
    // Do not transfer hashes between interners; they hash builders may be randomized.
    let (value, _hash) = src.resolve_with_hash(symbol);
    let value = value.ok_or(StorageError::MissingSource)?;
    Ok(dst.try_intern(value))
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
impl<T: StorageTransfer> StorageTransfer for Option<T> {
    fn intern_at(&self, src: &Storage, dst: &mut Storage) -> Result<Self, StorageError> {
        self.as_ref()
            .map(|inner| inner.intern_at(src, dst))
            .transpose()
    }
}
