use crate::mitm::storage::{
    Storage, StorageError, StorageTransfer,
    symbols::{Authority, Path, Query},
};

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Uri {
    pub authority: Authority,
    pub path: Option<Path>,
    pub query: Option<Query>,
}
impl Uri {
    pub fn from_path(
        authority: Authority,
        path: &str,
        storage: &mut Storage,
    ) -> Result<Self, StorageError> {
        let query_mid = path.find('?').unwrap_or(path.len());
        let (path, query) = path.split_at(query_mid);
        Ok(Self {
            authority,
            path: storage.intern(path)?,
            query: storage.intern(query)?,
        })
    }
}
impl StorageTransfer for Uri {
    fn intern_at(&self, src: &Storage, dst: &mut Storage) -> Result<Self, StorageError> {
        Ok(Self {
            authority: self.authority.intern_at(src, dst)?,
            path: self.path.intern_at(src, dst)?,
            query: self.query.intern_at(src, dst)?,
        })
    }
}
