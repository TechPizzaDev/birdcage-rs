use mem_dbg::MemSize;

use crate::{
    backend::{Backend, BackendError},
    symbol::{Symbol, expect_valid_symbol},
};
use core::{iter::Enumerate, marker::PhantomData, slice};
use std::{iter::FusedIterator, ops::Range};

const HASH_STORE_THRESHOLD: usize = 32;

/// Accumulates strings into a contiguous vector.
#[derive(Debug, MemSize)]
pub struct VecBackend<S> {
    ends: Vec<usize>,
    buffer: Vec<u8>,
    marker: PhantomData<S>,
}

impl<S> Clone for VecBackend<S> {
    fn clone(&self) -> Self {
        Self {
            ends: self.ends.clone(),
            buffer: self.buffer.clone(),
            marker: PhantomData,
        }
    }
}

impl<S> Default for VecBackend<S> {
    fn default() -> Self {
        Self {
            ends: Vec::default(),
            buffer: Vec::default(),
            marker: PhantomData,
        }
    }
}

impl<S: Symbol> VecBackend<S> {
    #[inline]
    fn next_symbol(&self) -> Option<S> {
        S::try_from_usize(self.ends.len())
    }

    #[inline]
    fn span_to_val(&self, index: Range<usize>) -> Option<&[u8]> {
        self.buffer.get(index)
    }

    #[inline]
    fn symbol_to_span(&self, symbol: S) -> Option<Range<usize>> {
        let index = symbol.to_usize();
        self.ends.get(index).map(|&to| {
            let from = self.ends.get(index.wrapping_sub(1)).copied().unwrap_or(0);
            from..to
        })
    }
}

impl<S: Symbol> Backend for VecBackend<S> {
    type Symbol = S;

    type Iter<'a>
        = Iter<'a, S>
    where
        Self: 'a;

    fn with_capacity(capacity: usize) -> Self {
        // According to google the approx. word length is 5.
        let default_word_len = 5;
        Self {
            ends: Vec::with_capacity(capacity),
            buffer: Vec::with_capacity(capacity * default_word_len),
            marker: PhantomData,
        }
    }

    fn try_intern(
        &mut self,
        value: &[u8],
        hash: Option<u64>,
    ) -> Result<Self::Symbol, BackendError> {
        let symbol = self.next_symbol().ok_or(BackendError::SymbolOverflow)?;
        let hash = (value.len() > HASH_STORE_THRESHOLD).then(|| hash.unwrap().to_ne_bytes());

        self.buffer
            .try_reserve(value.len() + hash.map_or(0, |s| s.len()))
            .map_err(BackendError::TryReserveContent)?;
        self.buffer.extend_from_slice(value);
        if let Some(hash) = hash {
            self.buffer.extend_from_slice(&hash);
        }

        let to = self.buffer.len();
        self.ends
            .try_reserve(1)
            .map_err(BackendError::TryReserveMetadata)?;
        self.ends.push(to);
        Ok(symbol)
    }

    #[inline]
    fn resolve_hash(&self, symbol: Self::Symbol) -> (Option<&[u8]>, Option<u64>) {
        let Some(value) = self
            .symbol_to_span(symbol)
            .and_then(|index| self.span_to_val(index))
        else {
            return (None, None);
        };

        if value.len() > HASH_STORE_THRESHOLD {
            let (value, tail) = value.split_at(value.len() - size_of::<u64>());
            let hash = tail.try_into().ok().map(u64::from_ne_bytes);
            return (Some(value), hash);
        }
        (Some(value), None)
    }

    #[inline]
    fn resolve(&self, symbol: Self::Symbol) -> Option<&[u8]> {
        self.resolve_hash(symbol).0
    }

    fn shrink_to_fit(&mut self) {
        self.ends.shrink_to_fit();
        self.buffer.shrink_to_fit();
    }

    #[inline]
    fn iter(&self) -> Self::Iter<'_> {
        Iter::new(self)
    }
}

impl<'a, S: Symbol> IntoIterator for &'a VecBackend<S> {
    type Item = (S, &'a [u8]);
    type IntoIter = Iter<'a, S>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

pub struct Iter<'a, S> {
    backend: &'a VecBackend<S>,
    start: usize,
    ends: Enumerate<slice::Iter<'a, usize>>,
}
impl<'a, S> Iter<'a, S> {
    #[inline]
    pub fn new(backend: &'a VecBackend<S>) -> Self {
        Self {
            backend,
            start: 0,
            ends: backend.ends.iter().enumerate(),
        }
    }
}
impl<'a, S: Symbol> Iterator for Iter<'a, S> {
    type Item = (S, &'a [u8]);

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.ends.size_hint()
    }

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.ends.next().map(|(id, &to)| {
            let from = core::mem::replace(&mut self.start, to);
            let val = self.backend.span_to_val(from..to);
            (
                expect_valid_symbol(id),
                // SAFETY: Spans are provided by backend
                unsafe { val.unwrap_unchecked() },
            )
        })
    }
}
impl<'a, S: Symbol> ExactSizeIterator for Iter<'a, S> {
    fn len(&self) -> usize {
        self.ends.len()
    }
}
impl<'a, S: Symbol> FusedIterator for Iter<'a, S> {}
