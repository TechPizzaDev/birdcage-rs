use std::{
    hash::BuildHasher,
    ops::{Deref, DerefMut},
};

use foldhash::fast::{FoldHasher, RandomState};
use hashbrown::HashTable;
use mem_dbg::{Boolean, False, FlatType, HashMap, MemSize, SizeFlags, True};

trait MemSizeHelper<T: Boolean> {
    fn mem_size_impl(&self, flags: SizeFlags, refs: &mut HashMap<usize, usize>) -> usize;
}

#[derive(Clone, Debug, Default)]
pub struct DefaultHashBuilder {
    inner: RandomState,
}
impl BuildHasher for DefaultHashBuilder {
    type Hasher = FoldHasher<'static>;

    fn build_hasher(&self) -> Self::Hasher {
        self.inner.build_hasher()
    }
}
impl FlatType for DefaultHashBuilder {
    type Flat = True;
}
impl MemSize for DefaultHashBuilder {
    fn mem_size_rec(&self, _flags: SizeFlags, _refs: &mut HashMap<usize, usize>) -> usize {
        size_of::<Self>()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Table<T>(HashTable<T>);

impl<T> Table<T> {
    pub fn with_capacity(capacity: usize) -> Self {
        Self(HashTable::with_capacity(capacity))
    }

    pub fn into_inner(self) -> HashTable<T> {
        self.0
    }
}
impl<T> Deref for Table<T> {
    type Target = HashTable<T>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl<T> DerefMut for Table<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
impl<T> Default for Table<T> {
    fn default() -> Self {
        Self(Default::default())
    }
}
impl<T> FlatType for Table<T> {
    type Flat = False;
}
impl<T: FlatType> MemSize for Table<T>
where
    Table<T>: MemSizeHelper<<T as FlatType>::Flat>,
{
    fn mem_size_rec(&self, flags: SizeFlags, refs: &mut HashMap<usize, usize>) -> usize {
        <Table<T> as MemSizeHelper<<T as FlatType>::Flat>>::mem_size_impl(self, flags, refs)
    }
}
impl<T: FlatType + MemSize> MemSizeHelper<True> for Table<T> {
    fn mem_size_impl(&self, flags: SizeFlags, _refs: &mut HashMap<usize, usize>) -> usize {
        let size = if flags.contains(SizeFlags::CAPACITY) {
            self.allocation_size()
        } else {
            core::mem::size_of::<T>() * self.len()
        };
        core::mem::size_of::<Table<T>>() + size
    }
}
impl<T: FlatType + MemSize> MemSizeHelper<False> for Table<T> {
    fn mem_size_impl(&self, flags: SizeFlags, refs: &mut HashMap<usize, usize>) -> usize {
        let size: usize = self.iter().map(|x| x.mem_size_rec(flags, refs)).sum();
        let overhead = if flags.contains(SizeFlags::CAPACITY) {
            self.allocation_size() - core::mem::size_of::<T>() * self.len()
        } else {
            0
        };
        core::mem::size_of::<Table<T>>() + size + overhead
    }
}
