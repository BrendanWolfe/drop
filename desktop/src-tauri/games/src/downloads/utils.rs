use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use download_manager::error::ApplicationDownloadError;
use sysinfo::{DiskRefreshKind, Disks};

pub fn get_disk_available(mount_point: PathBuf) -> Result<u64, ApplicationDownloadError> {
    disk_space(&mounted_disks(), &mount_point).map(|(_, available)| available)
}

pub fn mounted_disks() -> Disks {
    Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing().with_storage())
}

pub fn disk_space(
    disks: &Disks,
    destination: &Path,
) -> Result<(PathBuf, u64), ApplicationDownloadError> {
    // The planned install subfolder may not exist yet.
    let mut path = destination;
    let resolved = loop {
        match dunce::canonicalize(path) {
            Ok(path) => break path,
            Err(error) if error.kind() == io::ErrorKind::NotFound && path.parent().is_some() => {
                path = path.parent().unwrap();
            }
            Err(error) => return Err(error.into()),
        }
    };
    disks
        .iter()
        .filter(|disk| resolved.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().components().count())
        .map(|disk| (disk.mount_point().to_path_buf(), disk.available_space()))
        .ok_or_else(|| {
            ApplicationDownloadError::IoError(Arc::new(io::Error::other(format!(
                "Could not check free space at {}",
                destination.display()
            ))))
        })
}
