use crate::mitm::storage::{Storage, StorageError, StorageTransfer};
use crate::mitm::{Request, Response};

#[derive(Clone)]
pub struct Exchange {
    pub request: Request,
    pub response: Option<Response>,
}
impl StorageTransfer for Exchange {
    fn intern_at(&self, src: &Storage, dst: &mut Storage) -> Result<Self, StorageError> {
        Ok(Self {
            request: self.request.intern_at(src, dst)?,
            response: self.response.intern_at(src, dst)?,
        })
    }
}
