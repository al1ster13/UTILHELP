use crate::model::{CpuInfo, DiskInfo, GpuInfo, HardwareInfo, MemoryInfo, OsInfo};
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use winreg::enums::*;
use winreg::RegKey;
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
};
use windows_sys::Win32::System::SystemInformation::{GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO};

const DRIVE_FIXED: u32 = 3;
const GPU_CLASS_GUID: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";

/// Собрать сведения о железе только через реестр и WinAPI, без WMI/PowerShell.
pub fn scan_hardware() -> HardwareInfo {
    let os = read_os();
    let cpu = read_cpu();
    let memory = read_memory();
    let gpus = read_gpus();
    let disks = read_disks();
    let gpu_vendor = overall_gpu_vendor(&gpus);
    let cpu_vendor = cpu.vendor.clone();
    HardwareInfo {
        hostname: std::env::var("COMPUTERNAME").unwrap_or_default(),
        user_name: current_user_name(),
        os,
        cpu,
        memory,
        gpus,
        disks,
        gpu_vendor,
        cpu_vendor,
    }
}

/// Имя пользователя Windows для приветствия: USERNAME (Windows) или USER.
/// Не путать с именем компьютера (COMPUTERNAME): имя пользователя и имя хоста — разные вещи.
pub fn current_user_name() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_default()
}

fn read_os() -> OsInfo {
    let mut name = "Windows".to_string();
    let mut display_version = None;
    let mut build = None;
    if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion") {
        if let Ok(product) = key.get_value::<String, _>("ProductName") {
            name = product;
        }
        display_version = key.get_value::<String, _>("DisplayVersion").ok();
        let current_build = key
            .get_value::<String, _>("CurrentBuildNumber")
            .or_else(|_| key.get_value::<String, _>("CurrentBuild"))
            .ok();
        let ubr = key.get_value::<u32, _>("UBR").ok();
        if let Some(cb) = current_build {
            if let Ok(num) = cb.parse::<u32>() {
                if num >= 22000 && name.contains("Windows 10") {
                    name = name.replace("Windows 10", "Windows 11");
                }
            }
            build = Some(match ubr {
                Some(u) => format!("{cb}.{u}"),
                None => cb,
            });
        }
    }
    OsInfo {
        name,
        display_version,
        build,
        arch: if cfg!(target_pointer_width = "64") { "x64".to_string() } else { "x86".to_string() },
    }
}

fn read_cpu() -> CpuInfo {
    let mut name = String::new();
    let mut vendor_id = String::new();
    if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0") {
        name = key.get_value::<String, _>("ProcessorNameString").unwrap_or_default().trim().to_string();
        vendor_id = key.get_value::<String, _>("VendorIdentifier").unwrap_or_default().trim().to_string();
    }
    let threads = unsafe {
        let mut info: SYSTEM_INFO = std::mem::zeroed();
        GetSystemInfo(&mut info);
        info.dwNumberOfProcessors
    };
    let vendor = detect_cpu_vendor(&format!("{name} {vendor_id}"));
    CpuInfo { name, vendor, threads }
}

pub fn detect_cpu_vendor(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if lower.contains("intel") || lower.contains("genuineintel") || lower.contains("core i") || lower.contains("xeon") {
        "intel".to_string()
    } else if lower.contains("amd") || lower.contains("authenticamd") || lower.contains("ryzen") || lower.contains("athlon") {
        "amd".to_string()
    } else {
        "unknown".to_string()
    }
}

pub fn detect_gpu_vendor(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if lower.contains("nvidia") || lower.contains("geforce") || lower.contains("quadro") || lower.contains("rtx") || lower.contains("gtx") {
        "nvidia".to_string()
    } else if lower.contains("amd") || lower.contains("radeon") || lower.contains("advanced micro devices") {
        "amd".to_string()
    } else if lower.contains("intel") {
        "intel".to_string()
    } else {
        "unknown".to_string()
    }
}

fn overall_gpu_vendor(gpus: &[GpuInfo]) -> String {
    for preferred in ["nvidia", "amd", "intel"] {
        if gpus.iter().any(|g| g.vendor == preferred) {
            return preferred.to_string();
        }
    }
    "unknown".to_string()
}

fn read_memory() -> MemoryInfo {
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut status) != 0 {
            MemoryInfo {
                total_mb: status.ullTotalPhys / 1024 / 1024,
                available_mb: status.ullAvailPhys / 1024 / 1024,
            }
        } else {
            MemoryInfo { total_mb: 0, available_mb: 0 }
        }
    }
}

fn is_virtual_gpu(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("parsec virtual")
        || lower.contains("microsoft basic")
        || lower.contains("remote display")
        || lower.contains("virtual display")
        || lower.trim().is_empty()
}

fn read_gpus() -> Vec<GpuInfo> {
    let mut gpus = Vec::new();
    let Ok(class) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(format!("SYSTEM\\CurrentControlSet\\Control\\Class\\{GPU_CLASS_GUID}"))
    else {
        return gpus;
    };
    for sub_name in class.enum_keys().flatten() {
        let Ok(sub) = class.open_subkey(&sub_name) else { continue };
        let name = sub.get_value::<String, _>("DriverDesc").unwrap_or_default().trim().to_string();
        if is_virtual_gpu(&name) {
            continue;
        }
        let provider = sub.get_value::<String, _>("ProviderName").ok();
        let driver_version = sub.get_value::<String, _>("DriverVersion").ok().map(|s| s.trim().to_string());
        let vendor = detect_gpu_vendor(&format!("{name} {}", provider.clone().unwrap_or_default()));
        let memory_mb = read_gpu_memory(&sub);
        gpus.push(GpuInfo { name, vendor, driver_version, memory_mb });
    }
    gpus.sort_by(|a, b| a.name.cmp(&b.name));
    gpus
}

fn read_gpu_memory(key: &RegKey) -> Option<u64> {
    if let Ok(raw) = key.get_raw_value("HardwareInformation.qwMemorySize") {
        let bytes = raw.bytes;
        if bytes.len() >= 8 {
            let value = u64::from_le_bytes(bytes[..8].try_into().ok()?);
            if value > 0 {
                return Some(value / 1024 / 1024);
            }
        }
    }
    if let Ok(raw) = key.get_raw_value("HardwareInformation.MemorySize") {
        let bytes = raw.bytes;
        match bytes.len() {
            4 => {
                let value = u32::from_le_bytes(bytes[..4].try_into().ok()?) as u64;
                if value > 0 { return Some(value / 1024 / 1024); }
            }
            8 => {
                let value = u64::from_le_bytes(bytes[..8].try_into().ok()?);
                if value > 0 { return Some(value / 1024 / 1024); }
            }
            _ => {}
        }
    }
    None
}

fn wide(path: &str) -> Vec<u16> {
    std::ffi::OsStr::new(path).encode_wide().chain(std::iter::once(0)).collect()
}

fn read_disks() -> Vec<DiskInfo> {
    let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string()).to_ascii_uppercase();
    let mut buffer = [0u16; 512];
    let len = unsafe { GetLogicalDriveStringsW(buffer.len() as u32, buffer.as_mut_ptr()) } as usize;
    if len == 0 {
        return Vec::new();
    }
    let mut disks = Vec::new();
    let mut start = 0usize;
    while start < len.min(buffer.len()) {
        let mut end = start;
        while end < buffer.len() && buffer[end] != 0 {
            end += 1;
        }
        if end == start {
            break;
        }
        let mount = String::from_utf16_lossy(&buffer[start..end]);
        start = end + 1;
        let mount_w = wide(&mount);
        let drive_type = unsafe { GetDriveTypeW(mount_w.as_ptr()) };
        if drive_type != DRIVE_FIXED {
            continue;
        }
        let mut free_available = 0u64;
        let mut total = 0u64;
        let mut total_free = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                mount_w.as_ptr(),
                &mut free_available,
                &mut total,
                &mut total_free,
            )
        };
        if ok == 0 || total == 0 {
            continue;
        }
        let mut label_buf = [0u16; 261];
        let label_ok = unsafe {
            GetVolumeInformationW(
                mount_w.as_ptr(),
                label_buf.as_mut_ptr(),
                label_buf.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        };
        let label = if label_ok != 0 {
            let end = label_buf.iter().position(|&c| c == 0).unwrap_or(label_buf.len());
            String::from_utf16_lossy(&label_buf[..end])
        } else {
            String::new()
        };
        let normalized = mount.trim_end_matches('\\').to_ascii_uppercase();
        disks.push(DiskInfo {
            mount: mount.trim_end_matches('\\').to_string(),
            label,
            total_bytes: total,
            free_bytes: free_available,
            is_system: normalized == system_drive,
        });
    }
    disks.sort_by(|a, b| b.is_system.cmp(&a.is_system).then(a.mount.cmp(&b.mount)));
    disks
}

/// Проверка существования файла в папке установки (включая подпапку Application).
pub fn exe_exists(location: &str, exe: &str) -> bool {
    let dir = Path::new(location);
    if dir.join(exe).is_file() {
        return true;
    }
    dir.join("Application").join(exe).is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_vendors() {
        assert_eq!(detect_cpu_vendor("AMD Ryzen 7 5700X 8-Core Processor AuthenticAMD"), "amd");
        assert_eq!(detect_cpu_vendor("12th Gen Intel(R) Core(TM) i5-12400 GenuineIntel"), "intel");
        assert_eq!(detect_cpu_vendor("Some CPU"), "unknown");
        assert_eq!(detect_gpu_vendor("NVIDIA GeForce RTX 5060"), "nvidia");
        assert_eq!(detect_gpu_vendor("AMD Radeon RX 7800 XT"), "amd");
        assert_eq!(detect_gpu_vendor("Intel(R) UHD Graphics 770"), "intel");
        assert_eq!(detect_gpu_vendor("Matrox"), "unknown");
    }

    #[test]
    fn overall_vendor_prefers_discrete_gpu() {
        let gpus = vec![
            GpuInfo { name: "Intel UHD".into(), vendor: "intel".into(), driver_version: None, memory_mb: None },
            GpuInfo { name: "RTX 5060".into(), vendor: "nvidia".into(), driver_version: None, memory_mb: None },
        ];
        assert_eq!(overall_gpu_vendor(&gpus), "nvidia");
        assert_eq!(overall_gpu_vendor(&[]), "unknown");
    }

    #[test]
    fn filters_virtual_gpus() {
        assert!(is_virtual_gpu("Parsec Virtual Display Adapter"));
        assert!(is_virtual_gpu("Microsoft Basic Display Adapter"));
        assert!(!is_virtual_gpu("NVIDIA GeForce RTX 5060"));
    }

    /// Живая проверка на текущей машине: cargo test -p utilhelp-core hardware_live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn hardware_live() {
        let hw = scan_hardware();
        println!("{}", serde_json::to_string_pretty(&hw).unwrap());
        assert!(!hw.cpu.name.is_empty());
        assert!(hw.memory.total_mb > 0);
        assert!(!hw.os.name.is_empty());
        assert!(!hw.disks.is_empty());
    }
}
