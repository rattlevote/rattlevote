//! The journal's file. This part is not proved: it is tested, and kept small. `keeper::Disk` says
//! what the proof takes from it.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::keeper::Disk;

pub struct FileDisk {
    path: PathBuf,
    /// None until the file is opened, or made.
    file: Option<File>,
    size: u64,
    /// Why the last call said no.
    pub error: Option<io::Error>,
}

impl FileDisk {
    pub fn new(path: &Path) -> FileDisk {
        FileDisk { path: path.to_path_buf(), file: None, size: 0, error: None }
    }

    fn ask<T>(&mut self, f: impl FnOnce(&mut FileDisk) -> io::Result<T>) -> Option<T> {
        match f(self) {
            Ok(x) => Some(x),
            Err(e) => {
                self.error = Some(e);
                None
            }
        }
    }

    fn opened(&mut self) -> io::Result<&mut File> {
        self.file.as_mut().ok_or(io::Error::from(io::ErrorKind::NotFound))
    }
}

impl Disk for FileDisk {
    fn read(&mut self) -> Option<Vec<u8>> {
        self.ask(|d| {
            let mut file = OpenOptions::new().read(true).append(true).open(&d.path)?;
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            d.size = bytes.len() as u64;
            d.file = Some(file);
            Ok(bytes)
        })
    }

    fn keep(&mut self, len: usize) -> bool {
        self.ask(|d| {
            let shorter = (len as u64) < d.size;
            let file = d.opened()?;
            if shorter {
                file.set_len(len as u64)?;
            }
            file.sync_all()?;
            d.size = len as u64;
            Ok(())
        })
        .is_some()
    }

    fn add(&mut self, bytes: &[u8]) -> bool {
        self.ask(|d| {
            let file = d.opened()?;
            file.write_all(bytes)?;
            file.sync_data()?;
            d.size += bytes.len() as u64;
            Ok(())
        })
        .is_some()
    }

    /// Writes a file beside the old one, makes the disk hold it, and only then gives it the name.
    fn replace(&mut self, bytes: &[u8]) -> bool {
        self.ask(|d| {
            let mut name = d.path.as_os_str().to_os_string();
            name.push(".new");
            let beside = PathBuf::from(name);
            let mut file = File::create(&beside)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            fs::rename(&beside, &d.path)?;
            sync_folder(&d.path)?;
            d.file = Some(file);
            d.size = bytes.len() as u64;
            Ok(())
        })
        .is_some()
    }

    fn size(&self) -> u64 {
        self.size
    }
}

fn sync_folder(path: &Path) -> io::Result<()> {
    let folder = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    File::open(folder)?.sync_all()
}
