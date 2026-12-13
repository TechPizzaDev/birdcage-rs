use std::{ffi::OsString, fmt::Debug, marker::PhantomData};

use crate::io::FilePath;

pub trait IngestFilter: Sized {
    type Error: Debug;

    fn test_file(&self, entry: &FilePath) -> Result<bool, Self::Error>;

    fn and<T: IngestFilter>(self, rhs: T) -> AndFilter<Self, T, ()> {
        AndFilter::new(self, rhs)
    }

    fn or<T: IngestFilter>(self, rhs: T) -> OrFilter<Self, T, ()> {
        OrFilter::new(self, rhs)
    }
}

#[derive(Debug, Clone)]
pub struct AndFilter<L, R, E> {
    lhs: L,
    rhs: R,
    marker: PhantomData<Result<bool, E>>,
}
impl<L, R, E> AndFilter<L, R, E> {
    pub fn new(lhs: L, rhs: R) -> Self {
        AndFilter {
            lhs,
            rhs,
            marker: PhantomData,
        }
    }
}
impl<L, R, E> IngestFilter for AndFilter<L, R, E>
where
    L: IngestFilter,
    R: IngestFilter,
    E: Debug + From<L::Error> + From<R::Error>,
{
    type Error = E;

    fn test_file(&self, entry: &FilePath) -> Result<bool, Self::Error> {
        Ok(self.lhs.test_file(entry)? && self.rhs.test_file(entry)?)
    }
}

#[derive(Debug, Clone)]
pub struct OrFilter<L, R, E> {
    lhs: L,
    rhs: R,
    marker: PhantomData<Result<bool, E>>,
}
impl<L, R, E> OrFilter<L, R, E> {
    pub fn new(lhs: L, rhs: R) -> Self {
        OrFilter {
            lhs,
            rhs,
            marker: PhantomData,
        }
    }
}
impl<L, R, E> IngestFilter for OrFilter<L, R, E>
where
    L: IngestFilter,
    R: IngestFilter,
    E: Debug + From<L::Error> + From<R::Error>,
{
    type Error = E;

    fn test_file(&self, entry: &FilePath) -> Result<bool, Self::Error> {
        Ok(self.lhs.test_file(entry)? || self.rhs.test_file(entry)?)
    }
}

#[derive(Debug, Clone)]
pub struct ExtFilter {
    ext: OsString,
}
impl ExtFilter {
    pub fn new(path: OsString) -> Self {
        ExtFilter { ext: path }
    }
}
impl IngestFilter for ExtFilter {
    type Error = ();

    fn test_file(&self, path: &FilePath) -> Result<bool, Self::Error> {
        if path.path().extension() == Some(&self.ext) {
            Ok(true)
        } else {
            Ok(false)
        }
    }
}
