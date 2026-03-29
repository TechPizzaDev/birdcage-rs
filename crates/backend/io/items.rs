use std::{
    fmt::Debug,
    fs::{DirEntry, File, FileType},
    ops::Deref,
    path::{Path, PathBuf},
};

use nameof::name_of_type;

#[derive(Debug, Clone)]
pub struct FsPath {
    path: PathBuf,
    ty: FileType,
}
impl FsPath {
    pub fn new(path: PathBuf, ty: FileType) -> Self {
        Self { path, ty }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn file_type(&self) -> FileType {
        self.ty
    }

    pub fn into_path(self) -> PathBuf {
        self.path
    }
}
impl TryFrom<DirEntry> for FsPath {
    type Error = std::io::Error;

    fn try_from(entry: DirEntry) -> Result<Self, Self::Error> {
        Ok(Self {
            ty: entry.file_type()?,
            path: entry.path(),
        })
    }
}
impl TryFrom<PathBuf> for FsPath {
    type Error = std::io::Error;

    fn try_from(path: PathBuf) -> Result<Self, Self::Error> {
        let file = File::open(&path)?;
        let meta = file.metadata()?;
        Ok(Self {
            path,
            ty: meta.file_type(),
        })
    }
}

#[derive(Clone)]
pub struct DirPath(FsPath);
impl DirPath {
    pub fn new(path: PathBuf, ty: FileType) -> Self {
        assert!(ty.is_dir());
        Self(FsPath::new(path, ty))
    }

    pub fn into_path(self) -> PathBuf {
        self.0.into_path()
    }
}
impl Debug for DirPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple(name_of_type!(DirPath))
            .field(&self.path())
            .finish()
    }
}
impl Deref for DirPath {
    type Target = FsPath;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl From<DirPath> for FsPath {
    fn from(value: DirPath) -> Self {
        value.0
    }
}
impl TryFrom<FsPath> for DirPath {
    type Error = FilePath;

    fn try_from(item: FsPath) -> Result<Self, Self::Error> {
        if item.file_type().is_dir() {
            Ok(DirPath(item))
        } else {
            Err(FilePath(item))
        }
    }
}
impl TryFrom<PathBuf> for DirPath {
    type Error = Result<FilePath, std::io::Error>;

    fn try_from(path: PathBuf) -> Result<Self, Self::Error> {
        let path = FsPath::try_from(path).map_err(Err)?;
        DirPath::try_from(path).map_err(Ok)
    }
}

#[derive(Clone)]
pub struct FilePath(FsPath);
impl FilePath {
    pub fn new(path: PathBuf, ty: FileType) -> Self {
        assert!(!ty.is_dir());
        Self(FsPath::new(path, ty))
    }

    pub fn into_path(self) -> PathBuf {
        self.0.into_path()
    }
}
impl Debug for FilePath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple(name_of_type!(FilePath))
            .field(&self.path())
            .finish()
    }
}
impl Deref for FilePath {
    type Target = FsPath;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl From<FilePath> for FsPath {
    fn from(value: FilePath) -> Self {
        value.0
    }
}
impl TryFrom<FsPath> for FilePath {
    type Error = DirPath;

    fn try_from(item: FsPath) -> Result<Self, Self::Error> {
        if item.file_type().is_dir() {
            Err(DirPath(item))
        } else {
            Ok(FilePath(item))
        }
    }
}
impl TryFrom<PathBuf> for FilePath {
    type Error = Result<DirPath, std::io::Error>;

    fn try_from(path: PathBuf) -> Result<Self, Self::Error> {
        let path = FsPath::try_from(path).map_err(Err)?;
        FilePath::try_from(path).map_err(Ok)
    }
}
