mod vec;

use std::collections::TryReserveError;

use super::symbol::Symbol;

pub use vec::VecBackend;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum BackendError {
    SymbolOverflow,
    TryReserveContent(TryReserveError),
    TryReserveDedup(TryReserveError),
    TryReserveMetadata(TryReserveError),
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SymbolOverflow => f.write_str("symbol type overflown"),
            Self::TryReserveContent(err) => write!(f, "reserving capacity for content ({})", err),
            Self::TryReserveDedup(err) => {
                write!(f, "reserving capacity for deduplicator ({})", err)
            }
            Self::TryReserveMetadata(err) => write!(f, "reserving capacity for metadata ({})", err),
        }
    }
}

pub trait Backend {
    /// The symbol used by the interner backend.
    type Symbol: Symbol;

    /// The iterator over the symbols and their values.
    type Iter<'a>: Iterator<Item = (Self::Symbol, &'a [u8])>
    where
        Self: 'a;

    /// Creates a new backend for the given capacity for values.
    fn with_capacity(capacity: usize) -> Self;

    fn len(&self) -> usize;

    /// Interns the given value and returns its symbol.
    fn try_intern(&mut self, value: &[u8], hash: u64) -> Result<Self::Symbol, BackendError>;

    /// Interns the given static value and returns its symbol.
    fn try_intern_static(
        &mut self,
        value: &'static [u8],
        hash: u64,
    ) -> Result<Self::Symbol, BackendError> {
        // The default implementation simply forwards to the normal [`intern`]
        // implementation. Backends that can optimize for this use case should
        // implement this method.
        self.try_intern(value, hash)
    }

    /// Shrink backend capacity to fit interned symbols exactly.
    fn shrink_to_fit(&mut self);

    /// Resolves the given symbol to its contents.
    fn resolve(&self, symbol: Self::Symbol) -> Option<&[u8]>;

    fn resolve_hash(&self, symbol: Self::Symbol) -> (Option<&[u8]>, Option<u64>);

    /// Creates an iterator that yields all interned values and their symbols.
    fn iter(&self) -> Self::Iter<'_>;
}
