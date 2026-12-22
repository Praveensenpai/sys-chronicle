use std::ffi::CString;
use std::fs;
use std::io;
use std::path::PathBuf;

/// Bytes contained in one gibibyte.
const BYTES_PER_GIB: u64 = 1024 * 1024 * 1024;

/// Mount point of the primary filesystem.
const ROOT_MOUNT_POINT: &str = "/";

/// Prefix stripped from raw device names for display purposes.
const DEVICE_PREFIX: &str = "/dev/";

/// Kernel mount table. Reading procfs never blocks on remote or FUSE mounts.
const MOUNTS_PATH: &str = "/proc/mounts";

/// Sysfs attribute used to classify rotational media.
const ROTATIONAL_ATTR: &str = "/sys/block/{device}/queue/rotational";

/// Capacity snapshot of the filesystem backing the root mount.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DiskSnapshot {
    pub device: String,
    pub mount_point: String,
    pub file_system: String,
    pub media_type: String,
    pub used_gb: u64,
    pub total_gb: u64,
    pub used_pct: f32,
}

impl DiskSnapshot {
    /// Short description of the volume, for example `nvme0n1p2 (ext4, SSD) on /`.
    pub fn label(&self) -> String {
        let media = if self.media_type.is_empty() {
            String::new()
        } else {
            format!(", {}", self.media_type)
        };
        format!(
            "{} ({}{}) on {}",
            self.device, self.file_system, media, self.mount_point
        )
    }
}

/// Mount identity of the root filesystem parsed from `/proc/mounts`.
#[derive(Debug, Clone, PartialEq)]
struct RootMount {
    device: String,
    file_system: String,
}

/// Raw capacity numbers returned by `statvfs`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Capacity {
    total_bytes: u64,
    available_bytes: u64,
}

/// Samples capacity of the filesystem backing the root mount.
///
/// Only `statvfs("/")` is issued. Enumerating every mount (as
/// `sysinfo::Disks::new_with_refreshed_list()` does) calls `statvfs` on
/// network and FUSE mounts, which blocks indefinitely when a mount such as
/// sshfs is hung.
pub fn sample_primary_disk() -> Option<DiskSnapshot> {
    let mount = read_root_mount().unwrap_or_else(|| RootMount {
        device: "root".to_string(),
        file_system: "unknown".to_string(),
    });
    let capacity = statvfs_root()?;
    Some(build_snapshot(&mount, capacity))
}

fn read_root_mount() -> Option<RootMount> {
    let content = fs::read_to_string(MOUNTS_PATH).ok()?;
    parse_root_mount(&content)
}

fn parse_root_mount(content: &str) -> Option<RootMount> {
    content.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        let device = fields.next()?;
        let mount_point = fields.next()?;
        let file_system = fields.next()?;
        if mount_point != ROOT_MOUNT_POINT || file_system == "rootfs" {
            return None;
        }
        Some(RootMount {
            device: device.to_string(),
            file_system: file_system.to_string(),
        })
    })
}

fn statvfs_root() -> Option<Capacity> {
    let path = CString::new(ROOT_MOUNT_POINT).ok()?;
    let stats = loop {
        let mut raw: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: `path` is a valid NUL-terminated C string and `raw` is writable.
        let result = unsafe { libc::statvfs(path.as_ptr(), &mut raw) };
        if result == 0 {
            break raw;
        }
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return None;
        }
    };

    let block_size = stats.f_bsize;
    let total_blocks = stats.f_blocks;
    let available_blocks = stats.f_bavail;
    let total_bytes = block_size.saturating_mul(total_blocks);
    if total_bytes == 0 {
        return None;
    }
    Some(Capacity {
        total_bytes,
        available_bytes: block_size.saturating_mul(available_blocks),
    })
}

fn build_snapshot(mount: &RootMount, capacity: Capacity) -> DiskSnapshot {
    let used_bytes = capacity
        .total_bytes
        .saturating_sub(capacity.available_bytes);
    DiskSnapshot {
        device: device_name(&mount.device),
        mount_point: ROOT_MOUNT_POINT.to_string(),
        file_system: mount.file_system.clone(),
        media_type: media_type(&mount.device),
        used_gb: used_bytes / BYTES_PER_GIB,
        total_gb: capacity.total_bytes / BYTES_PER_GIB,
        used_pct: usage_pct(used_bytes, capacity.total_bytes),
    }
}

/// Percentage of the volume that is in use.
fn usage_pct(used_bytes: u64, total_bytes: u64) -> f32 {
    if total_bytes == 0 {
        return 0.0;
    }
    (used_bytes as f64 / total_bytes as f64 * 100.0) as f32
}

/// Renders a device name without the `/dev/` prefix.
fn device_name(raw: &str) -> String {
    raw.strip_prefix(DEVICE_PREFIX).unwrap_or(raw).to_string()
}

/// Resolves the `/sys/block` entry backing a mounted device.
fn block_device(device: &str) -> String {
    let resolved = fs::canonicalize(device).unwrap_or_else(|_| PathBuf::from(device));
    let resolved = resolved.to_string_lossy().to_string();
    let name = resolved.strip_prefix(DEVICE_PREFIX).unwrap_or(&resolved);
    if name.starts_with("sd") || name.starts_with("vd") {
        return name
            .trim_end_matches(|c: char| c.is_ascii_digit())
            .to_string();
    }
    if name.starts_with("nvme") || name.starts_with("mmcblk") {
        return name
            .split_once('p')
            .map_or(name, |(base, _)| base)
            .to_string();
    }
    name.to_string()
}

fn media_type(device: &str) -> String {
    let block = block_device(device);
    let attr_path = ROTATIONAL_ATTR.replace("{device}", &block);
    match fs::read_to_string(attr_path)
        .ok()
        .and_then(|value| value.trim().parse::<u8>().ok())
    {
        Some(1) => "HDD".to_string(),
        Some(0) => "SSD".to_string(),
        _ => "Unknown".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root_mount(device: &str, file_system: &str) -> RootMount {
        RootMount {
            device: device.to_string(),
            file_system: file_system.to_string(),
        }
    }

    fn capacity(total_gb: u64, available_gb: u64) -> Capacity {
        Capacity {
            total_bytes: total_gb * BYTES_PER_GIB,
            available_bytes: available_gb * BYTES_PER_GIB,
        }
    }

    #[test]
    fn parses_the_root_mount_from_proc_mounts() {
        let table = "\
proc /proc proc rw,nosuid,nodev,noexec,relatime 0 0
/dev/nvme0n1p2 / btrfs rw,relatime,compress=zstd 0 0
neko@mochi:/home/neko /home/paisen/mnt/neko fuse.sshfs rw,nosuid,nodev 0 0
";
        assert_eq!(
            parse_root_mount(table),
            Some(root_mount("/dev/nvme0n1p2", "btrfs"))
        );
    }

    #[test]
    fn skips_rootfs_and_non_root_mount_lines() {
        let table = "rootfs / rootfs rw 0 0\n/dev/sda1 /home ext4 rw 0 0\nbroken\n";
        assert!(parse_root_mount(table).is_none());
    }

    #[test]
    fn computes_used_capacity_and_percentage() {
        let snap = build_snapshot(&root_mount("/dev/nvme0n1p2", "ext4"), capacity(512, 128));
        assert_eq!(snap.used_gb, 384);
        assert_eq!(snap.total_gb, 512);
        assert!((snap.used_pct - 75.0).abs() < 0.01);
    }

    #[test]
    fn reports_zero_percentage_for_an_empty_volume() {
        assert!((usage_pct(0, 0) - 0.0).abs() < f32::EPSILON);
    }

    #[test]
    fn clamps_used_capacity_when_available_exceeds_total() {
        let oversized = Capacity {
            total_bytes: 100 * BYTES_PER_GIB,
            available_bytes: 200 * BYTES_PER_GIB,
        };
        let snap = build_snapshot(&root_mount("/dev/nvme0n1p2", "ext4"), oversized);
        assert_eq!(snap.used_gb, 0);
        assert!((snap.used_pct - 0.0).abs() < f32::EPSILON);
    }

    #[test]
    fn renders_the_device_label_without_dev_prefix() {
        let snap = DiskSnapshot {
            device: "nvme0n1p2".to_string(),
            mount_point: "/".to_string(),
            file_system: "ext4".to_string(),
            media_type: "SSD".to_string(),
            used_gb: 384,
            total_gb: 512,
            used_pct: 75.0,
        };
        assert_eq!(snap.label(), "nvme0n1p2 (ext4, SSD) on /");
    }

    #[test]
    fn strips_the_dev_prefix_from_raw_device_names() {
        assert_eq!(device_name("/dev/nvme0n1p2"), "nvme0n1p2");
        assert_eq!(device_name("/dev/mapper/root"), "mapper/root");
        assert_eq!(device_name("overlay"), "overlay");
    }

    #[test]
    fn normalizes_block_device_names_for_sysfs_lookup() {
        assert_eq!(block_device("/dev/nvme0n1p2"), "nvme0n1");
        assert_eq!(block_device("/dev/sda1"), "sda");
        assert_eq!(block_device("/dev/mmcblk0p1"), "mmcblk0");
        assert_eq!(block_device("overlay"), "overlay");
    }
}
