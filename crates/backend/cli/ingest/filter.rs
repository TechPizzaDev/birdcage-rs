use std::{ffi::OsString, fmt::Debug};

use crate::io::FilePath;

pub trait IngestFilter {
    type Error: Debug;

    fn test_file(&self, entry: &FilePath) -> Result<bool, Self::Error>;
}

pub struct MatchingExtFilter {
    ext: OsString,
}
impl MatchingExtFilter {
    pub fn new(path: OsString) -> Self {
        MatchingExtFilter { ext: path }
    }
}
impl IngestFilter for MatchingExtFilter {
    type Error = ();

    fn test_file(&self, path: &FilePath) -> Result<bool, Self::Error> {
        if path.path().extension() == Some(&self.ext) {
            Ok(true)
        } else {
            Ok(false)
        }
    }
}
