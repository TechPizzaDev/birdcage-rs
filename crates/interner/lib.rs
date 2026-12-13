#![feature(try_reserve_kind)]
#![feature(impl_trait_in_assoc_type)]

mod backend;
pub mod symbol;
mod table;

pub use backend::BackendError;

use mem_dbg::MemSize;
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{SeqAccess, Visitor},
};

use core::fmt;
use std::{
    collections::{TryReserveError, TryReserveErrorKind},
    fmt::Display,
    hash::{BuildHasher, Hash},
    marker::PhantomData,
};

use crate::{
    backend::{Backend, VecBackend},
    symbol::Symbol,
    table::{DefaultHashBuilder, Table},
};

use self::symbol::DefaultSymbol;

pub trait Interner {
    type Symbol: Symbol;

    type Value<'a>
    where
        Self: 'a;

    type Ref<'a>: ?Sized
    where
        Self: 'a;

    type Iter<'a>: Iterator<Item = (Self::Symbol, Self::Ref<'a>)>
    where
        Self: 'a;

    /// Returns the number of items interned by the interner.
    fn len(&self) -> usize;

    /// Returns `true` if the interner has no interned items.
    fn is_empty(&self) -> bool;

    /// Returns an iterator that yields all symbols and their interned values.
    fn iter<'a>(&'a self) -> Self::Iter<'a>;

    fn intern<'a>(&mut self, value: Self::Value<'a>) -> ValueResult<Self::Symbol, Self::Value<'a>>
    where
        Self: 'a;
}

trait HashInterner<H: BuildHasher>: Interner {
    fn with_capacity_and_hasher(capacity: usize, hash_builder: H) -> Self;
}

#[derive(Clone, Debug, MemSize)]
pub struct BlobInterner<S = DefaultSymbol, H = DefaultHashBuilder> {
    dedup: Table<S>,
    hash_builder: H,
    backend: VecBackend<S>,
}

#[derive(Clone, Debug, MemSize)]
pub struct StrInterner<S = DefaultSymbol, H = DefaultHashBuilder>(BlobInterner<S, H>);

#[derive(Clone, Debug, MemSize)]
pub struct ValueInterner<V, S = DefaultSymbol, H = DefaultHashBuilder> {
    dedup: Table<S>,
    hash_builder: H,
    backend: Vec<V>,
}

impl<S: Symbol, H: BuildHasher> Interner for BlobInterner<S, H> {
    type Symbol = S;

    type Value<'a>
        = &'a [u8]
    where
        Self: 'a;

    type Ref<'a>
        = &'a [u8]
    where
        Self: 'a;

    type Iter<'a>
        = impl Iterator<Item = (S, Self::Ref<'a>)>
    where
        Self: 'a;

    fn len(&self) -> usize {
        self.dedup.len()
    }

    fn is_empty(&self) -> bool {
        self.dedup.is_empty()
    }

    fn iter<'a>(&'a self) -> Self::Iter<'a> {
        self.backend.iter()
    }

    fn intern<'a>(&mut self, value: Self::Value<'a>) -> ValueResult<Self::Symbol, Self::Value<'a>>
    where
        Self: 'a,
    {
        BlobInterner::intern(self, value, None)
    }
}

impl<S: Symbol, H: BuildHasher> HashInterner<H> for BlobInterner<S, H> {
    fn with_capacity_and_hasher(capacity: usize, hash_builder: H) -> Self {
        BlobInterner::with_capacity_and_hasher(capacity, hash_builder)
    }
}

impl<S: Symbol, H: BuildHasher> Interner for StrInterner<S, H> {
    type Symbol = S;

    type Value<'a>
        = &'a str
    where
        Self: 'a;

    type Ref<'a>
        = &'a str
    where
        Self: 'a;

    type Iter<'a>
        = impl Iterator<Item = (S, Self::Ref<'a>)>
    where
        Self: 'a;

    fn len(&self) -> usize {
        self.0.len()
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn iter<'a>(&'a self) -> Self::Iter<'a> {
        self.0
            .iter()
            .map(|(s, blob)| (s, from_utf8_unchecked(blob)))
    }

    fn intern<'a>(&mut self, value: Self::Value<'a>) -> ValueResult<Self::Symbol, Self::Value<'a>>
    where
        Self: 'a,
    {
        StrInterner::intern(self, value, None)
    }
}

impl<S: Symbol, H: BuildHasher> HashInterner<H> for StrInterner<S, H> {
    fn with_capacity_and_hasher(capacity: usize, hash_builder: H) -> Self {
        StrInterner::with_capacity_and_hasher(capacity, hash_builder)
    }
}

impl<V: Eq + Hash + fmt::Debug, S: Symbol, H: BuildHasher> Interner for ValueInterner<V, S, H> {
    type Symbol = S;

    type Value<'a>
        = V
    where
        Self: 'a;

    type Ref<'a>
        = &'a V
    where
        Self: 'a;

    type Iter<'a>
        = impl Iterator<Item = (S, Self::Ref<'a>)>
    where
        Self: 'a;

    fn len(&self) -> usize {
        self.dedup.len()
    }

    fn is_empty(&self) -> bool {
        self.dedup.is_empty()
    }

    fn iter<'a>(&'a self) -> Self::Iter<'a> {
        self.backend.iter().enumerate().map(|(index, value)| {
            let key = unsafe { S::try_from_usize(index).unwrap_unchecked() };
            (key, value)
        })
    }

    fn intern<'a>(&mut self, value: Self::Value<'a>) -> ValueResult<Self::Symbol, Self::Value<'a>>
    where
        Self: 'a,
    {
        ValueInterner::intern(self, value, None)
    }
}

impl<V: Eq + Hash + fmt::Debug, S: Symbol, H: BuildHasher> HashInterner<H>
    for ValueInterner<V, S, H>
{
    fn with_capacity_and_hasher(capacity: usize, hash_builder: H) -> Self {
        ValueInterner::with_capacity_and_hasher(capacity, hash_builder)
    }
}

/// SAFETY: Must only called for existing symbols.
#[inline]
const unsafe fn symbol_eq_unchecked<S: Symbol>(
    backend: &VecBackend<S>,
    value: &[u8],
) -> impl FnMut(&S) -> bool {
    move |symbol| {
        let other = backend.resolve(*symbol);
        value == unsafe { other.unwrap_unchecked() }
    }
}

#[inline]
fn unwrap_or_hash<T: Hash, H: BuildHasher>(hash: Option<u64>, hash_builder: &H, other: T) -> u64 {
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
            dedup: Table::default(),
            hash_builder,
            backend: VecBackend::default(),
        }
    }

    /// Creates a new empty [`BlobInterner`] with the given initial capacity and the given hasher.
    pub fn with_capacity_and_hasher(capacity: usize, hash_builder: H) -> Self {
        Self {
            dedup: Table::with_capacity(capacity),
            hash_builder,
            backend: VecBackend::with_capacity(capacity),
        }
    }

    /// Returns the symbol for the given string if any.
    ///
    /// Can be used to query if a string has already been interned without interning.
    pub fn get_with_hash(&self, value: &[u8], hash: u64) -> Option<S> {
        self.dedup
            .find(
                hash,
                // SAFETY: eq is only called for existing symbols
                unsafe { symbol_eq_unchecked(&self.backend, value) },
            )
            .copied()
    }

    /// Returns the symbol for the given string if any.
    ///
    /// Can be used to query if a string has already been interned without interning.
    pub fn get(&self, value: &[u8]) -> Option<(S, u64)> {
        let hash = self.hash_builder.hash_one(value);
        let symbol = self.get_with_hash(value, hash);
        symbol.map(|symbol| (symbol, hash))
    }

    fn intern_using<'a>(
        &mut self,
        value: &'a [u8],
        hash: u64,
        intern_fn: impl FnOnce(&mut VecBackend<S>, &'a [u8], u64) -> Result<S, BackendError>,
    ) -> ValueResult<S, &'a [u8]> {
        use hashbrown::hash_table::Entry;

        let hasher = |symbol: &S| {
            let (other, hash) = self.backend.resolve_hash(*symbol);
            // SAFETY: hasher is only called for existing symbols
            let other = unsafe { other.unwrap_unchecked() };
            unwrap_or_hash(hash, &self.hash_builder, other)
        };

        // There is no try_entry, so try reserving first.
        if let Err(err) = self.dedup.try_reserve(1, hasher) {
            return ValueResult::Err {
                value,
                inner: BackendError::TryReserveDedup(hashbrown_err_to_std(err)),
            };
        };
        match self.dedup.entry(
            hash,
            // SAFETY: eq is only called for existing symbols
            unsafe { symbol_eq_unchecked(&self.backend, value) },
            hasher,
        ) {
            Entry::Occupied(occupied) => {
                let key = *occupied.get();
                ValueResult::Occupied { value, key }
            }
            Entry::Vacant(vacant) => match intern_fn(&mut self.backend, value, hash) {
                Ok(key) => {
                    vacant.insert(key);
                    ValueResult::Ok { key }
                }
                Err(err) => ValueResult::Err {
                    value: value,
                    inner: err,
                },
            },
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
    pub fn resolve_with_hash(&self, symbol: S) -> (Option<&[u8]>, Option<u64>) {
        self.backend.resolve_hash(symbol)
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
    pub fn get_with_hash(&self, value: &str, hash: u64) -> Option<S> {
        self.0.get_with_hash(value.as_bytes(), hash)
    }

    /// Returns the symbol for the given string if any.
    ///
    /// Can be used to query if a string has already been interned without interning.
    pub fn get(&self, value: &str) -> Option<(S, u64)> {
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
    pub fn resolve_with_hash(&self, symbol: S) -> (Option<&str>, Option<u64>) {
        let (val, hash) = self.0.resolve_with_hash(symbol);
        (val.map(from_utf8_unchecked), hash)
    }

    /// Returns the string for the given `symbol` if any.
    pub fn resolve(&self, symbol: S) -> Option<&str> {
        self.0.resolve(symbol).map(from_utf8_unchecked)
    }

    pub fn iter_2<'a>(&'a self) -> impl Iterator<Item = (S, &'a str)> {
        self.0.dedup.iter().map(|&s| {
            let val = self.0.backend.resolve(s).unwrap();
            (s, str::from_utf8(val).unwrap())
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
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

    #[inline]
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

    #[inline]
    pub fn unwrap_key(self) -> Option<S> {
        match self {
            ValueResult::Ok { key } => Some(key),
            ValueResult::Occupied { key, .. } => Some(key),
            ValueResult::Err { .. } => None,
        }
    }
}

impl<V, S: Symbol, H: BuildHasher> ValueInterner<V, S, H> {
    /// Creates a new empty [`BlobInterner`] with the given hasher.
    pub fn with_hasher(hash_builder: H) -> Self {
        Self {
            dedup: Table::default(),
            hash_builder,
            backend: Vec::default(),
        }
    }

    /// Creates a new empty [`BlobInterner`] with the given initial capacity and the given hasher.
    pub fn with_capacity_and_hasher(capacity: usize, hash_builder: H) -> Self {
        Self {
            dedup: Table::with_capacity(capacity),
            hash_builder,
            backend: Vec::with_capacity(capacity),
        }
    }
}

impl<V: Eq + Hash + fmt::Debug, S: Symbol, H: BuildHasher> ValueInterner<V, S, H> {
    /// SAFETY: Must only called for existing symbols.
    #[inline]
    const unsafe fn symbol_eq_unchecked(backend: &Vec<V>, value: &V) -> impl FnMut(&S) -> bool {
        move |symbol| value == unsafe { backend.get_unchecked(symbol.to_usize()) }
    }

    /// Returns the symbol for the given string if any.
    ///
    /// Can be used to query if a string has already been interned without interning.
    pub fn get_with_hash(&self, value: &V, hash: u64) -> Option<S> {
        self.dedup
            .find(
                hash,
                // SAFETY: eq is only called for existing symbols
                unsafe { Self::symbol_eq_unchecked(&self.backend, value) },
            )
            .copied()
    }

    /// Returns the symbol for the given string if any.
    ///
    /// Can be used to query if a string has already been interned without interning.
    pub fn get(&self, value: &V) -> (Option<S>, Option<u64>) {
        let hash = self.hash_builder.hash_one(value);
        let symbol = self.get_with_hash(value, hash);
        (symbol, Some(hash))
    }

    pub fn intern(&mut self, value: V, hash: Option<u64>) -> ValueResult<S, V> {
        use hashbrown::hash_table::Entry;

        let hasher = |symbol: &S| {
            let other = unsafe { self.backend.get_unchecked(symbol.to_usize()) };
            self.hash_builder.hash_one(other)
        };

        // There is no try_entry, so try reserving first.
        if let Err(err) = self.dedup.try_reserve(1, hasher) {
            return ValueResult::err(
                value,
                BackendError::TryReserveDedup(hashbrown_err_to_std(err)),
            );
        };
        match self.dedup.entry(
            unwrap_or_hash(hash, &self.hash_builder, &value),
            // SAFETY: eq is only called for existing symbols
            unsafe { Self::symbol_eq_unchecked(&self.backend, &value) },
            hasher,
        ) {
            Entry::Occupied(occupied) => {
                let key = *occupied.get();
                ValueResult::Occupied { value, key }
            }
            Entry::Vacant(vacant) => {
                let Some(key) = S::try_from_usize(self.backend.len()) else {
                    return ValueResult::err(value, BackendError::SymbolOverflow);
                };
                if let Err(inner) = self.backend.try_reserve(1) {
                    return ValueResult::err(value, BackendError::TryReserveContent(inner));
                }
                self.backend.push(value);

                vacant.insert(key);
                ValueResult::Ok { key }
            }
        }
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
    pub fn resolve_with_hash(&self, symbol: S) -> (Option<&V>, Option<u64>) {
        let value = self.resolve(symbol);
        (value, value.map(|v| self.hash_builder.hash_one(v)))
    }

    pub fn iter(&self) -> impl Iterator<Item = (S, &V)> {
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
            dedup: Table::default(),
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
            dedup: Table::default(),
            hash_builder: H::default(),
            backend: Vec::default(),
        }
    }
}

impl<Sym, H> Serialize for BlobInterner<Sym, H>
where
    Sym: Symbol,
    H: BuildHasher,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut prev_idx: usize = 0;
        serializer.collect_seq(self.iter().map(|(sym, val)| {
            #[cfg(debug_assertions)]
            verify_backend_sym(sym.to_usize(), &mut prev_idx);
            val
        }))
    }
}
impl<'de, Sym, H> Deserialize<'de> for BlobInterner<Sym, H>
where
    Sym: Symbol,
    H: BuildHasher + Default + 'de,
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(HashSeqVisitor::<H, BlobInterner<Sym, H>> {
            hash_builder: H::default(),
            marker: PhantomData,
        })
    }
}

impl<Sym, H> Serialize for StrInterner<Sym, H>
where
    Sym: Symbol,
    H: BuildHasher,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut prev_idx: usize = 0;
        serializer.collect_seq(self.iter().map(|(sym, val)| {
            #[cfg(debug_assertions)]
            verify_backend_sym(sym.to_usize(), &mut prev_idx);
            val
        }))
    }
}
impl<'de, Sym, H> Deserialize<'de> for StrInterner<Sym, H>
where
    Sym: Symbol,
    H: BuildHasher + Default + 'de,
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // SAFETY: use StrInterner to properly deserialize str (BlobInterner would not)
        deserializer.deserialize_seq(HashSeqVisitor::<H, StrInterner<Sym, H>> {
            hash_builder: H::default(),
            marker: PhantomData,
        })
    }
}

impl<V, Sym, H> Serialize for ValueInterner<V, Sym, H>
where
    V: Eq + Hash + fmt::Debug + Serialize,
    Sym: Symbol,
    H: BuildHasher,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut prev_idx: usize = 0;
        serializer.collect_seq(self.iter().map(|(sym, val)| {
            verify_backend_sym(sym.to_usize(), &mut prev_idx);
            val
        }))
    }
}
impl<'de, V, Sym, H> Deserialize<'de> for ValueInterner<V, Sym, H>
where
    V: Eq + Hash + fmt::Debug + Deserialize<'de> + 'de,
    Sym: Symbol,
    H: BuildHasher + Default + 'de,
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(HashSeqVisitor::<H, ValueInterner<V, Sym, H>> {
            hash_builder: H::default(),
            marker: PhantomData,
        })
    }
}

struct HashSeqVisitor<H, Int> {
    hash_builder: H,
    marker: PhantomData<Int>,
}

impl<'de, H, I> Visitor<'de> for HashSeqVisitor<H, I>
where
    H: BuildHasher + 'de,
    I: HashInterner<H> + 'de,
    I::Value<'de>: Deserialize<'de>,
{
    type Value = I;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a sequence")
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let capacity = cautious_cap::<<I as Interner>::Value<'_>>(seq.size_hint());
        let mut interner = I::with_capacity_and_hasher(capacity, self.hash_builder);
        while let Some(value) = match seq.next_element() {
            Ok(val) => val,
            Err(err) => return Err(err),
        } {
            let res = interner.intern(value);
            if let Some(err) = intern_result_to_err(res) {
                return Err(err);
            }
        }

        Ok(interner)
    }
}

/// Verify that the iterator is ordered and without gaps
fn verify_backend_sym(curr: usize, prev: &mut usize) {
    assert_eq!(*prev, curr);
    *prev += 1;
}

fn cautious_cap<Element>(hint: Option<usize>) -> usize {
    use std::mem;
    const MAX_PREALLOC_BYTES: usize = 1024 * 1024;

    if mem::size_of::<Element>() == 0 {
        0
    } else {
        std::cmp::min(
            hint.unwrap_or(0),
            MAX_PREALLOC_BYTES / mem::size_of::<Element>(),
        )
    }
}

fn intern_result_to_err<S: Display, V, E: serde::de::Error>(res: ValueResult<S, V>) -> Option<E> {
    match res {
        ValueResult::Ok { .. } => None,
        ValueResult::Occupied { key, .. } => {
            Some(E::custom(format_args!("duplicate symbol key `{}`", key)))
        }
        ValueResult::Err { inner, .. } => Some(E::custom(inner)),
    }
}

#[cfg(test)]
mod tests {
    use crate::{StrInterner, ValueResult};

    #[test]
    fn test_duplicates() {
        let value_1 = "a";
        let value_2 = "b";

        let mut interner: StrInterner = StrInterner::default();

        let sym_1 = interner.intern(value_1, None);
        let sym_2 = interner.intern(value_2, None);

        assert!(matches!(sym_1, ValueResult::Ok { .. }));
        assert!(matches!(sym_2, ValueResult::Ok { .. }));

        let dup_1 = interner.intern(value_1, None);
        let dup_2 = interner.intern(value_2, None);

        assert!(matches!(dup_1, ValueResult::Occupied { .. }));
        assert!(matches!(dup_2, ValueResult::Occupied { .. }));

        assert_eq!(sym_1.unwrap_key(), dup_1.unwrap_key());
        assert_eq!(sym_2.unwrap_key(), dup_2.unwrap_key());
    }
}
