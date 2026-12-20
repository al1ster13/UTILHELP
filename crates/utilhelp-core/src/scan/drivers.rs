use crate::model::InstalledDriver;
use std::collections::HashSet;
use winreg::enums::*;
use winreg::RegKey;

/// Классы устройств в HKLM\SYSTEM\CurrentControlSet\Control\Class.
pub fn scan_installed_drivers() -> Vec<InstalledDriver> {
    let mut drivers = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags("SYSTEM\\CurrentControlSet\\Control\\Class", KEY_READ)
    else {
        return drivers;
    };
    for class_id in root.enum_keys().flatten() {
        if !class_id.starts_with('{') {
            continue;
        }
        let Ok(class_key) = root.open_subkey_with_flags(&class_id, KEY_READ) else { continue };
        let class_name = class_key
            .get_value::<String, _>("")
            .ok()
            .or_else(|| class_key.get_value::<String, _>("Class").ok())
            .unwrap_or_else(|| "Устройства".to_string());
        for instance in class_key.enum_keys().flatten() {
            if instance.eq_ignore_ascii_case("Properties") {
                continue;
            }
            let Ok(sub) = class_key.open_subkey_with_flags(&instance, KEY_READ) else { continue };
            let name = sub
                .get_value::<String, _>("DriverDesc")
                .unwrap_or_default()
                .trim()
                .to_string();
            if !should_include_driver(&name) {
                continue;
            }
            let version = sub
                .get_value::<String, _>("DriverVersion")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let provider = sub
                .get_value::<String, _>("ProviderName")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let date = sub
                .get_value::<String, _>("DriverDate")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let inf = sub
                .get_value::<String, _>("InfPath")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let device_id = sub
                .get_value::<String, _>("MatchingDeviceId")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());

            let dedup_key = (name.to_ascii_lowercase(), version.clone().unwrap_or_default().to_ascii_lowercase());
            if !seen.insert(dedup_key) {
                continue;
            }
            drivers.push(InstalledDriver {
                name,
                version,
                provider,
                class: class_name.clone(),
                date,
                inf,
                device_id,
            });
        }
    }
    drivers.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    drivers
}

/// Исключаем стандартные и виртуальные драйверы, которые ничего не говорят пользователю.
pub fn should_include_driver(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.chars().count() < 3 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    const EXCLUDE: [&str; 8] = [
        "generic",
        "standard",
        "basic display",
        "basic render",
        "microsoft",
        "windows",
        "root enumerated",
        "virtual",
    ];
    if EXCLUDE.iter().any(|word| lower.contains(word)) {
        // Некоторые полезные драйверы содержат "virtual" (например, аудио), но в каталоге их нет.
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_standard_drivers() {
        assert!(should_include_driver("NVIDIA GeForce RTX 5060"));
        assert!(should_include_driver("Realtek(R) Audio"));
        assert!(!should_include_driver("Microsoft Basic Display Adapter"));
        assert!(!should_include_driver("Generic PnP Monitor"));
        assert!(!should_include_driver("Standard SATA AHCI Controller"));
        assert!(!should_include_driver("Windows Hello Face"));
        assert!(!should_include_driver("X"));
    }

    /// Живой скан драйверов: cargo test -p utilhelp-core drivers_live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn drivers_live() {
        let drivers = scan_installed_drivers();
        println!("installed drivers: {}", drivers.len());
        for d in drivers.iter().take(20) {
            println!("  [{}] {} {:?} ({:?})", d.class, d.name, d.version, d.provider);
        }
        assert!(drivers.len() > 5, "драйверов слишком мало");
    }
}
