#![feature(try_reserve_kind)]

mod backend;
pub mod symbol;

pub use backend::BackendError;

use std::{
    collections::{TryReserveError, TryReserveErrorKind},
    hash::{BuildHasher, Hash},
};

use hashbrown::{DefaultHashBuilder, HashTable};
use mem_dbg::MemSize;

use crate::{
    backend::{Backend, VecBackend},
    symbol::Symbol,
};

use self::symbol::DefaultSymbol;

pub trait Interner {
    /// Returns the number of elements interned by the interner.
    fn len(&self) -> usize;

    /// Returns `true` if the interner has no interned values.
    fn is_empty(&self) -> bool;
}

#[derive(Clone)]
pub struct BlobInterner<S = DefaultSymbol, H = DefaultHashBuilder> {
    dedup: HashTable<S>,
    hash_builder: H,
    backend: VecBackend<S>,
}

#[derive(Clone, MemSize)]
pub struct StrInterner<S = DefaultSymbol, H = DefaultHashBuilder>(BlobInterner<S, H>);

pub struct ValueInterner<V, S = DefaultSymbol, H = DefaultHashBuilder> {
    dedup: HashTable<S>,
    hash_builder: H,
    backend: Vec<V>,
}

impl<S, H> Interner for BlobInterner<S, H> {
    fn len(&self) -> usize {
        self.dedup.len()
    }

    fn is_empty(&self) -> bool {
        self.dedup.is_empty()
    }
}

impl<S, H> Interner for StrInterner<S, H> {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<V, S, H> Interner for ValueInterner<V, S, H> {
    fn len(&self) -> usize {
        self.dedup.len()
    }

    fn is_empty(&self) -> bool {
        self.dedup.is_empty()
    }
}

#[inline]
const fn symbol_eq_unchecked<S: Symbol>(
    backend: &VecBackend<S>,
    value: &[u8],
) -> impl FnMut(&S) -> bool {
    move |symbol| {
        let other = backend.resolve(*symbol);
        value == unsafe { other.unwrap_unchecked() }
    }
}

#[inline]
fn unwrap_or_hash<H: BuildHasher>(hash: Option<u64>, hash_builder: &H, other: &[u8]) -> u64 {
    match hash {
        Some(hash) => hash,
        None => hash_builder.hash_one(other),
    }
}

#[inline]
fn hashbrown_err_to_std(err: hashbrown::TryReserveError) -> TryReserveError {
    match err {
        hashbrown::TryReserveError::CapacityOverflow => TryReserveErrorKind::CapacityOverflow,
        hashbrown::TryReserveError::AllocError { layout } => TryReserveErrorKind::AllocError {
            layout,
            non_exhaustive: (),
        },
    }
    .into()
}

#[inline]
const fn from_utf8_unchecked(v: &[u8]) -> &str {
    unsafe { str::from_utf8_unchecked(v) }
}

impl<S: Symbol, H: BuildHasher> BlobInterner<S, H> {
    /// Creates a new empty [`BlobInterner`] with the given hasher.
    pub fn with_hasher(hash_builder: H) -> Self {
        Self {
            dedup: HashTable::default(),
            hash_builder,
            backend: VecBackend::default(),
        }
    }

    /// Creates a new empty [`BlobInterner`] with the given initial capacity and the given hasher.
    pub fn with_capacity_and_hasher(capacity: usize, hash_builder: H) -> Self {
        Self {
            dedup: HashTable::with_capacity(capacity),
            hash_builder,
            backend: VecBackend::with_capacity(capacity),
        }
    }

    /// Returns the symbol for the given string if any.
    ///
    /// Can be used to query if a string has already been interned without interning.
    pub fn get_hashed(&self, value: &[u8], hash: u64) -> Option<S> {
        self.dedup
            .find(hash, symbol_eq_unchecked(&self.backend, value))
            .copied()
    }

    /// Returns the symbol for the given string if any.
    ///
    /// Can be used to query if a string has already been interned without interning.
    pub fn get(&self, value: &[u8]) -> (Option<S>, Option<u64>) {
        let hash = self.hash_builder.hash_one(value);
        let symbol = self.get_hashed(value, hash);
        (symbol, Some(hash))
    }

    fn intern_using<'a>(
        &mut self,
        value: &'a [u8],
        hash: u64,
        intern_fn: impl FnOnce(&mut VecBackend<S>, &'a [u8], Option<u64>) -> Result<S, BackendError>,
    ) -> ValueResult<S, &'a [u8]> {
        if let Some(&key) = self
            .dedup
            .find(hash, symbol_eq_unchecked(&self.backend, value))
        {
            return ValueResult::Ok { key };
        }
        // TODO: mark with unlikely/cold_path?

        let key = match intern_fn(&mut self.backend, value, Some(hash)) {
            Ok(key) => key,
            Err(err) => {
                return ValueResult::Err {
                    value: value,
                    inner: err,
                };
            }
        };

        let hasher = |symbol: &S| {
            let (other, hash) = self.backend.resolve_hash(*symbol);
            unwrap_or_hash(hash, &self.hash_builder, unsafe {
                other.unwrap_unchecked()
            })
        };
        if let Err(err) = self.dedup.try_reserve(1, hasher) {
            return ValueResult::Err {
                value,
                inner: BackendError::TryReserveDedup(hashbrown_err_to_std(err)),
            };
        };

        let entry = self.dedup.insert_unique(hash, key, hasher);
        ValueResult::Occupied {
            value,
            key: *entry.get(),
        }
    }

    /// Interns the given string.
    ///
    /// Returns a symbol for resolution into the original string.
    pub fn intern<'a>(&mut self, value: &'a [u8], hash: Option<u64>) -> ValueResult<S, &'a [u8]> {
        let hash = unwrap_or_hash(hash, &self.hash_builder, value);
        self.intern_using(value, hash, <VecBackend<S> as Backend>::try_intern)
    }

    /// Interns the given `'static` string.
    ///
    /// Returns a symbol for resolution into the original string.
    ///
    /// # Note
    ///
    /// This is more efficient than [`BlobInterner::intern`] since it might
    /// avoid some memory allocations if the backends supports this.
    pub fn intern_static(&mut self, value: &'static [u8]) -> ValueResult<S, &'static [u8]> {
        let hash = self.hash_builder.hash_one(value);
        self.intern_using(value, hash, <VecBackend<S> as Backend>::try_intern_static)
    }

    /// Shrink backend capacity to fit the interned strings exactly.
    pub fn shrink_to_fit(&mut self) {
        self.backend.shrink_to_fit()
    }

    /// Returns the string for the given `symbol`` if any.
    pub fn resolve(&self, symbol: S) -> Option<&[u8]> {
        self.backend.resolve(symbol)
    }

    /// Returns the string for the given `symbol`` if any.
    pub fn resolve_hash(&self, symbol: S) -> (Option<&[u8]>, Option<u64>) {
        self.backend.resolve_hash(symbol)
    }

    /// Returns an iterator that yields all interned strings and their symbols.
    pub fn iter(&self) -> <VecBackend<S> as Backend>::Iter<'_> {
        self.backend.iter()
    }
}

impl<S: Symbol, H: BuildHasher> StrInterner<S, H> {
    /// Creates a new empty [`StrInterner`] with the given hasher.
    pub fn with_hasher(hash_builder: H) -> Self {
        Self(BlobInterner::with_hasher(hash_builder))
    }

    /// Creates a new empty [`StrInterner`] with the given initial capacity and the given hasher.
    pub fn with_capacity_and_hasher(capacity: usize, hash_builder: H) -> Self {
        Self(BlobInterner::with_capacity_and_hasher(
            capacity,
            hash_builder,
        ))
    }

    /// Returns the symbol for the given string if any.
    ///
    /// Can be used to query if a string has already been interned without interning.
    pub fn get_hashed(&self, value: &str, hash: u64) -> Option<S> {
        self.0.get_hashed(value.as_bytes(), hash)
    }

    /// Returns the symbol for the given string if any.
    ///
    /// Can be used to query if a string has already been interned without interning.
    pub fn get(&self, value: &str) -> (Option<S>, Option<u64>) {
        self.0.get(value.as_bytes())
    }

    /// Interns the given string.
    ///
    /// Returns a symbol for resolution into the original string.
    pub fn intern<'a>(&mut self, value: &'a str, hash: Option<u64>) -> ValueResult<S, &'a str> {
        self.0
            .intern(value.as_bytes(), hash)
            .map_val(from_utf8_unchecked)
    }

    /// Interns the given `'static` string.
    ///
    /// Returns a symbol for resolution into the original string.
    ///
    /// # Note
    ///
    /// This is more efficient than [`StrInterner::intern`] since it might
    /// avoid some memory allocations if the backends supports this.
    pub fn intern_static(&mut self, value: &'static str) -> ValueResult<S, &'static str> {
        self.0
            .intern_static(value.as_bytes())
            .map_val(from_utf8_unchecked)
    }

    /// Shrink backend capacity to fit the interned strings exactly.
    pub fn shrink_to_fit(&mut self) {
        self.0.shrink_to_fit()
    }

    /// Returns the string for the given `symbol` if any.
    pub fn resolve_hash(&self, symbol: S) -> (Option<&str>, Option<u64>) {
        let (val, hash) = self.0.resolve_hash(symbol);
        (val.map(from_utf8_unchecked), hash)
    }

    /// Returns the string for the given `symbol` if any.
    pub fn resolve(&self, symbol: S) -> Option<&str> {
        self.0.resolve(symbol).map(from_utf8_unchecked)
    }

    /// Returns an iterator that yields all interned strings and their symbols.
    pub fn iter<'a>(&'a self) -> impl Iterator<Item = (S, &'a str)> {
        self.0.iter().map(|(s, v)| (s, from_utf8_unchecked(v)))
    }
}

pub enum ValueResult<S, V> {
    Ok { key: S },
    Occupied { value: V, key: S },
    Err { value: V, inner: BackendError },
}
impl<S, V> ValueResult<S, V> {
    #[inline]
    pub fn err(value: V, inner: BackendError) -> Self {
        Self::Err { value, inner }
    }

    pub fn map_key<F, U>(self, op: F) -> ValueResult<U, V>
    where
        F: FnOnce(S) -> U,
    {
        use ValueResult::*;
        match self {
            Ok { key } => Ok { key: op(key) },
            Occupied { value, key } => Occupied {
                value,
                key: op(key),
            },
            Err { value, inner } => Err { value, inner },
        }
    }

    #[inline]
    pub fn map_val<F, U>(self, op: F) -> ValueResult<S, U>
    where
        F: FnOnce(V) -> U,
    {
        use ValueResult::*;
        match self {
            Ok { key } => Ok { key },
            Occupied { value, key } => Occupied {
                value: op(value),
                key,
            },
            Err { value, inner } => Err {
                value: op(value),
                inner,
            },
        }
    }
}

impl<V: Eq + Hash, S: Symbol, H: BuildHasher> ValueInterner<V, S, H> {
    #[inline]
    const fn symbol_eq_unchecked(backend: &Vec<V>, value: &V) -> impl FnMut(&S) -> bool {
        move |symbol| value == unsafe { backend.get_unchecked(symbol.to_usize()) }
    }

    /// Creates a new empty [`BlobInterner`] with the given hasher.
    pub fn with_hasher(hash_builder: H) -> Self {
        Self {
            dedup: HashTable::default(),
            hash_builder,
            backend: Vec::default(),
        }
    }

    /// Creates a new empty [`BlobInterner`] with the given initial capacity and the given hasher.
    pub fn with_capacity_and_hasher(capacity: usize, hash_builder: H) -> Self {
        Self {
            dedup: HashTable::with_capacity(capacity),
            hash_builder,
            backend: Vec::with_capacity(capacity),
        }
    }

    /// Returns the symbol for the given string if any.
    ///
    /// Can be used to query if a string has already been interned without interning.
    pub fn get_hashed(&self, value: &V, hash: u64) -> Option<S> {
        self.dedup
            .find(hash, Self::symbol_eq_unchecked(&self.backend, value))
            .copied()
    }

    /// Returns the symbol for the given string if any.
    ///
    /// Can be used to query if a string has already been interned without interning.
    pub fn get(&self, value: &V) -> (Option<S>, Option<u64>) {
        let hash = self.hash_builder.hash_one(value);
        let symbol = self.get_hashed(value, hash);
        (symbol, Some(hash))
    }

    pub fn intern(&mut self, value: V, hash: Option<u64>) -> ValueResult<S, V> {
        let hash = match hash {
            Some(hash) => hash,
            None => self.hash_builder.hash_one(&value),
        };
        if let Some(&key) = self
            .dedup
            .find(hash, Self::symbol_eq_unchecked(&self.backend, &value))
        {
            return ValueResult::Occupied { value, key };
        }
        // TODO: mark with unlikely/cold_path?

        let key = match S::try_from_usize(self.backend.len()) {
            Some(k) => k,
            None => return ValueResult::err(value, BackendError::SymbolOverflow),
        };
        if let Err(inner) = self.backend.try_reserve(1) {
            return ValueResult::err(value, BackendError::TryReserveContent(inner));
        };

        let hasher = |symbol: &S| {
            let other = unsafe { self.backend.get_unchecked(symbol.to_usize()) };
            self.hash_builder.hash_one(other)
        };
        if let Err(err) = self.dedup.try_reserve(1, hasher) {
            return ValueResult::err(
                value,
                BackendError::TryReserveDedup(hashbrown_err_to_std(err)),
            );
        };
        let entry = self.dedup.insert_unique(hash, key, hasher);

        self.backend.push(value);
        ValueResult::Ok { key: *entry.get() }
    }

    /// Shrink backend capacity to fit the interned strings exactly.
    pub fn shrink_to_fit(&mut self) {
        self.backend.shrink_to_fit()
    }

    /// Returns the string for the given `symbol`` if any.
    pub fn resolve(&self, symbol: S) -> Option<&V> {
        self.backend.get(symbol.to_usize())
    }

    /// Returns the string for the given `symbol`` if any.
    pub fn resolve_hash(&self, symbol: S) -> (Option<&V>, Option<u64>) {
        let value = self.resolve(symbol);
        (value, value.map(|v| self.hash_builder.hash_one(v)))
    }

    /// Returns an iterator that yields all interned strings and their symbols.
    pub fn iter<'a>(&'a self) -> impl Iterator<Item = (S, &'a V)> {
        self.backend.iter().enumerate().map(|(index, value)| {
            let key = unsafe { S::try_from_usize(index).unwrap_unchecked() };
            (key, value)
        })
    }

    /// Returns an iterator that yields all interned strings and their symbols.
    pub fn into_iter(self) -> impl Iterator<Item = (S, V)> {
        self.backend.into_iter().enumerate().map(|(index, value)| {
            let key = unsafe { S::try_from_usize(index).unwrap_unchecked() };
            (key, value)
        })
    }
}

impl<S, H: Default> Default for BlobInterner<S, H> {
    fn default() -> Self {
        Self {
            dedup: HashTable::default(),
            hash_builder: H::default(),
            backend: VecBackend::default(),
        }
    }
}

impl<S, H: Default> Default for StrInterner<S, H> {
    fn default() -> Self {
        Self(BlobInterner::default())
    }
}

impl<V, S, H: Default> Default for ValueInterner<V, S, H> {
    fn default() -> Self {
        Self {
            dedup: HashTable::default(),
            hash_builder: H::default(),
            backend: Vec::default(),
        }
    }
}

impl<S, H> MemSize for BlobInterner<S, H> {
    fn mem_size(&self, flags: mem_dbg::SizeFlags) -> usize {
        let mut bytes = core::mem::size_of::<Self>();
        bytes += if flags.contains(mem_dbg::SizeFlags::CAPACITY) {
            self.dedup.capacity()
        } else {
            self.dedup.len()
        } * size_of::<S>();
        bytes += self.backend.mem_size(flags) - core::mem::size_of::<VecBackend<S>>();
        bytes
    }
}

impl<V, S, H> MemSize for ValueInterner<V, S, H>
where
    Vec<V>: MemSize,
{
    fn mem_size(&self, flags: mem_dbg::SizeFlags) -> usize {
        let mut bytes = core::mem::size_of::<Self>();
        bytes += if flags.contains(mem_dbg::SizeFlags::CAPACITY) {
            self.dedup.capacity()
        } else {
            self.dedup.len()
        } * size_of::<S>();
        bytes += self.backend.mem_size(flags) - core::mem::size_of::<VecBackend<S>>();
        bytes
    }
}
