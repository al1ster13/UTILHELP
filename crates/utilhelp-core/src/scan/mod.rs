//! Нативное сканирование системы: реестр программ, классы драйверов, железо.

pub mod drivers;
pub mod hardware;
pub mod programs;

use crate::catalog::Catalog;
use crate::error::Result;
use crate::model::{InstalledDriver, InstalledMatch, InstalledProgram, ItemKind, ScanReport};
use crate::paths::AppPaths;
use crate::util::{atomic_write, now_iso};
use regex::Regex;
use std::collections::HashMap;
use std::path::Path;

/// Полный скан: реестр + железо + сопоставление с каталогом.
pub fn scan_system(catalog: &Catalog) -> ScanReport {
    let installed_programs = programs::scan_installed_programs();
    let installed_drivers = drivers::scan_installed_drivers();
    let hardware = hardware::scan_hardware();
    let (program_matches, driver_matches) =
        match_catalog(catalog, &installed_programs, &installed_drivers, &hardware);
    ScanReport {
        scanned_at: now_iso(),
        installed_programs,
        installed_drivers,
        hardware,
        programs: program_matches,
        drivers: driver_matches,
    }
}

/// Сопоставление записей каталога с установленными программами, драйверами и компонентами.
pub fn match_catalog(
    catalog: &Catalog,
    installed_programs: &[InstalledProgram],
    installed_drivers: &[InstalledDriver],
    hardware: &crate::model::HardwareInfo,
) -> (HashMap<String, InstalledMatch>, HashMap<String, InstalledMatch>) {
    let mut program_matches = HashMap::new();
    let mut driver_matches = HashMap::new();

    // Кандидаты-программы: имя, версия, папка.
    let program_candidates: Vec<Candidate> = installed_programs
        .iter()
        .map(|p| Candidate {
            name: p.name.clone(),
            version: p.version.clone(),
            location: p.install_location.clone(),
        })
        .collect();

    // Кандидаты-драйверы: записи классов + системные компоненты + программы (для Java/.NET/VC++ и т.п.).
    let mut driver_candidates: Vec<Candidate> = installed_drivers
        .iter()
        .map(|d| Candidate { name: d.name.clone(), version: d.version.clone(), location: None })
        .collect();
    driver_candidates.extend(program_candidates.iter().cloned());
    driver_candidates.extend(system_components(hardware));

    for item in &catalog.items {
        let compiled = compile_rules(&effective_match_rules(item));
        let outcome = match item.kind {
            ItemKind::Program => best_match(&compiled, &program_candidates),
            ItemKind::Driver => best_match(&compiled, &driver_candidates),
        };
        match item.kind {
            ItemKind::Program => {
                program_matches.insert(item.id.clone(), outcome);
            }
            ItemKind::Driver => {
                driver_matches.insert(item.id.clone(), outcome);
            }
        }
    }
    (program_matches, driver_matches)
}

#[derive(Clone, Debug)]
struct Candidate {
    name: String,
    version: Option<String>,
    location: Option<String>,
}

struct CompiledRules {
    names: Vec<Regex>,
    exes: Vec<String>,
}

/// Канонические правила Visual C++ для известных id: не зависят от устаревших regex
/// в удалённом каталоге, различают архитектуру и понимают новые имена установщиков
/// (`Microsoft Visual C++ v14 Redistributable (x64)` и старые `2015-2022 ...`).
/// exe-fallback для них отключён: старые пакеты в Package Cache содержат те же
/// `vcredist_x64.exe`/`vcredist_x86.exe` и давали ложные совпадения.
fn effective_match_rules(item: &crate::model::CatalogItem) -> crate::model::MatchRules {
    fn vc(pattern: &str) -> crate::model::MatchRules {
        crate::model::MatchRules {
            names: vec![pattern.to_string()],
            exe: Vec::new(),
        }
    }
    if item.kind == ItemKind::Driver {
        match item.id.as_str() {
            "vcredist-x64" => return vc(r"^Microsoft Visual C\+\+ (?:20\d{2}-20\d{2}|v14) Redistributable\s*\(x64\)"),
            "vcredist-x86" => return vc(r"^Microsoft Visual C\+\+ (?:20\d{2}-20\d{2}|v14) Redistributable\s*\(x86\)"),
            "vcredist-2010-x64" => return vc(r"^Microsoft Visual C\+\+ 2010\s+x64\s+Redistributable"),
            "vcredist-2010-x86" => return vc(r"^Microsoft Visual C\+\+ 2010\s+x86\s+Redistributable"),
            "vcredist-2012-x64" => return vc(r"^Microsoft Visual C\+\+ 2012.*Redistributable.*\(x64\)"),
            "vcredist-2012-x86" => return vc(r"^Microsoft Visual C\+\+ 2012.*Redistributable.*\(x86\)"),
            "vcredist-2013-x64" => return vc(r"^Microsoft Visual C\+\+ 2013.*Redistributable.*\(x64\)"),
            "vcredist-2013-x86" => return vc(r"^Microsoft Visual C\+\+ 2013.*Redistributable.*\(x86\)"),
            _ => {}
        }
    }
    item.match_rules.clone()
}

fn compile_rules(rules: &crate::model::MatchRules) -> CompiledRules {
    CompiledRules {
        names: rules.names.iter().filter_map(|p| Regex::new(p).ok()).collect(),
        exes: rules.exe.iter().map(|s| s.to_ascii_lowercase()).collect(),
    }
}

/// При совпадении разных правил выигрывает более раннее в `match.names` (автор каталога
/// ставит более точное правило первым: например `^NVIDIA App.*` раньше `^NVIDIA .*Graphics Driver.*`,
/// иначе версия драйвера 32.x перезаписала бы версию приложения 11.x).
/// При совпадении одного и того же правила выбираем более новую установленную версию
/// (например, два Visual C++ 2013: 12.0.30501 и 12.0.40664).
fn prefer_candidate(candidate: &Candidate, current: &Candidate) -> bool {
    match (&candidate.version, &current.version) {
        (Some(new), Some(old)) => match crate::version::compare(new, old) {
            Some(std::cmp::Ordering::Greater) => true,
            Some(std::cmp::Ordering::Less) => false,
            _ => candidate.name.len() > current.name.len(),
        },
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => candidate.name.len() > current.name.len(),
    }
}

fn best_match(rules: &CompiledRules, candidates: &[Candidate]) -> InstalledMatch {
    let mut best: Option<(&Candidate, usize)> = None; // candidate, index правила
    for candidate in candidates {
        for (idx, re) in rules.names.iter().enumerate() {
            if !re.is_match(&candidate.name) {
                continue;
            }
            let replace = match best {
                None => true,
                Some((best_c, best_idx)) => {
                    if idx != best_idx {
                        idx < best_idx
                    } else {
                        prefer_candidate(candidate, best_c)
                    }
                }
            };
            if replace {
                best = Some((candidate, idx));
            }
        }
    }
    if let Some((candidate, _)) = best {
        return InstalledMatch {
            installed: true,
            name: Some(candidate.name.clone()),
            version: candidate.version.clone(),
            location: candidate.location.clone(),
        };
    }
    // Запасной вариант: файл из match.exe в папке установки.
    if !rules.exes.is_empty() {
        for candidate in candidates {
            let Some(location) = &candidate.location else { continue };
            for exe in &rules.exes {
                if hardware::exe_exists(location, exe) {
                    return InstalledMatch {
                        installed: true,
                        name: Some(candidate.name.clone()),
                        version: candidate.version.clone(),
                        location: Some(location.clone()),
                    };
                }
            }
        }
    }
    InstalledMatch::default()
}

/// Системные компоненты, которые не являются отдельными программами в Uninstall.
fn system_components(_hardware: &crate::model::HardwareInfo) -> Vec<Candidate> {
    let mut out = Vec::new();
    // DirectX Runtime: d3d11.dll + dxgi.dll присутствуют в современной Windows.
    let system32 = std::env::var("SystemRoot")
        .map(|root| Path::new(&root).join("System32"))
        .unwrap_or_else(|_| Path::new("C:\\Windows\\System32").to_path_buf());
    if system32.join("d3d11.dll").is_file() && system32.join("dxgi.dll").is_file() {
        let version = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
            .open_subkey("SOFTWARE\\Microsoft\\DirectX")
            .ok()
            .and_then(|k| k.get_value::<String, _>("Version").ok())
            .map(|v| {
                if v.starts_with("4.") { "12".to_string() } else { v }
            })
            .or_else(|| Some("12".to_string()));
        out.push(Candidate { name: "DirectX Runtime".to_string(), version, location: None });
    }
    out
}

/// Сохранить отчёт скана (атомарно).
pub fn save_scan_cache(paths: &AppPaths, report: &ScanReport) -> Result<()> {
    let json = serde_json::to_vec(report)?;
    atomic_write(&paths.scan_cache_file(), &json)?;
    Ok(())
}

pub fn load_scan_cache(paths: &AppPaths) -> Option<ScanReport> {
    let text = std::fs::read_to_string(paths.scan_cache_file()).ok()?;
    serde_json::from_str::<ScanReport>(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::model::HardwareInfo;

    fn program(name: &str, version: Option<&str>, loc: Option<&str>) -> InstalledProgram {
        InstalledProgram {
            name: name.into(),
            version: version.map(|s| s.into()),
            publisher: None,
            install_location: loc.map(|s| s.into()),
            uninstall_string: None,
            display_icon: None,
            estimated_size_kb: None,
            registry_key: "test".into(),
        }
    }

    fn driver(name: &str, version: Option<&str>) -> InstalledDriver {
        InstalledDriver {
            name: name.into(),
            version: version.map(|s| s.into()),
            provider: None,
            class: "Test".into(),
            date: None,
            inf: None,
            device_id: None,
        }
    }

    #[test]
    fn matches_browsers_without_cross_matches() {
        let catalog = Catalog::from_json_str(crate::catalog::BUILTIN_CATALOG).unwrap();
        let installed = vec![
            program("Opera GX Stable", Some("101.0.1"), Some("C:\\Opera GX")),
            program("Yandex Music", Some("5.132.0"), Some("C:\\YandexMusic")),
            program("Google Chrome", Some("131.0.0.0"), None),
            program("Rufus", Some("4.13"), None),
        ];
        let (matches, _) = match_catalog(&catalog, &installed, &[], &HardwareInfo::empty());
        assert!(matches["opera-gx"].installed);
        assert!(!matches["opera"].installed, "Opera GX не должна считаться установленной Opera");
        assert!(matches["yandex-music"].installed);
        assert!(!matches["yandex-browser"].installed, "Yandex Music не должен считаться браузером");
        assert!(matches["chrome"].installed);
        assert_eq!(matches["chrome"].version.as_deref(), Some("131.0.0.0"));
        assert!(matches["rufus"].installed);
        assert!(!matches["vlc"].installed);
        assert_eq!(matches["rufus"].location.as_deref(), None);
    }

    #[test]
    fn matches_drivers_components_and_programs() {
        let catalog = Catalog::from_json_str(crate::catalog::BUILTIN_CATALOG).unwrap();
        let installed = vec![
            program("Microsoft Visual C++ 2015-2022 Redistributable (x64) - 14.44.35211", Some("14.44.35211.0"), None),
            program("Microsoft .NET Framework 4.8.1", Some("4.8.1"), None),
            program("Java 8 Update 471", Some("8.0.4710.9"), None),
        ];
        let drivers = vec![
            driver("NVIDIA GeForce RTX 5060", Some("32.0.15.6094")),
            driver("AMD Ryzen 7 5700X", Some("10.0.1.0")),
        ];
        let (_, matches) = match_catalog(&catalog, &installed, &drivers, &HardwareInfo::empty());
        assert!(matches["vcredist-x64"].installed);
        assert!(matches["dotnet-framework"].installed);
        assert!(matches["java-jre"].installed);
        assert!(matches["nvidia-app"].installed);
        assert_eq!(matches["nvidia-app"].version.as_deref(), Some("32.0.15.6094"));
        assert!(!matches["amd-adrenalin"].installed);
        assert!(!matches["amd-ryzen-master"].installed);
    }

    #[test]
    fn earlier_rule_wins_over_longer_regex_for_nvidia_app() {
        let catalog = Catalog::from_json_str(crate::catalog::BUILTIN_CATALOG).unwrap();
        // Драйвер в списке идёт первым, а NVIDIA App — последней: порядок кандидатов не важен.
        let drivers = vec![driver("NVIDIA GeForce RTX 5060", Some("32.0.15.6094"))];
        let installed = vec![program("NVIDIA App", Some("11.0.9.603"), Some("C:\\NVIDIA App"))];
        let (_, matches) = match_catalog(&catalog, &installed, &drivers, &HardwareInfo::empty());
        assert_eq!(matches["nvidia-app"].version.as_deref(), Some("11.0.9.603"));
        assert_eq!(matches["nvidia-app"].name.as_deref(), Some("NVIDIA App"));

        // Прямой тест best_match: короткое раннее правило бьёт более длинное позднее.
        let rules = CompiledRules {
            names: vec![
                Regex::new(r"^NVIDIA App").unwrap(),
                Regex::new(r"^NVIDIA .*Graphics Driver.*").unwrap(),
            ],
            exes: vec![],
        };
        let candidates = vec![
            Candidate { name: "NVIDIA GeForce Graphics Driver".into(), version: Some("32.0".into()), location: None },
            Candidate { name: "NVIDIA App".into(), version: Some("11.0".into()), location: None },
        ];
        assert_eq!(best_match(&rules, &candidates).version.as_deref(), Some("11.0"));
    }

    #[test]
    fn matches_new_vcredist_names_and_picks_highest_version() {
        let root = std::env::temp_dir().join(format!("uh-vcredist-match-{}", std::process::id()));
        let old_2012_dir = root.join("vc2012-x64-cache");
        std::fs::create_dir_all(&old_2012_dir).unwrap();
        std::fs::write(old_2012_dir.join("vcredist_x64.exe"), b"x").unwrap();

        let mut catalog = Catalog::from_json_str(crate::catalog::BUILTIN_CATALOG).unwrap();
        // Имитируем устаревшее правило из удалённого каталога: оно не знает новое имя v14
        // и падало в exe-fallback на старый пакет Visual C++ 2012.
        if let Some(item) = catalog.items.iter_mut().find(|item| item.id == "vcredist-x64") {
            item.match_rules = crate::model::MatchRules {
                names: vec![r"^Microsoft Visual C\+\+ 2015-2022 Redistributable.*x64.*".to_string()],
                exe: vec!["vcredist_x64.exe".to_string()],
            };
        }

        let old_dir = Some(old_2012_dir.to_string_lossy().to_string());
        let installed = vec![
            program("Microsoft Visual C++ v14 Redistributable (x64) - 14.52.37029", Some("14.52.37029.0"), None),
            program("Microsoft Visual C++ v14 Redistributable (x86) - 14.52.37029", Some("14.52.37029.0"), None),
            program("Microsoft Visual C++ 2013 Redistributable (x64) - 12.0.30501", Some("12.0.30501.0"), None),
            program("Microsoft Visual C++ 2013 Redistributable (x64) - 12.0.40664", Some("12.0.40664.0"), None),
            program("Microsoft Visual C++ 2013 Redistributable (x86) - 12.0.30501", Some("12.0.30501.0"), None),
            program("Microsoft Visual C++ 2013 Redistributable (x86) - 12.0.40664", Some("12.0.40664.0"), None),
            program("Microsoft Visual C++ 2012 Redistributable (x64) - 11.0.61030", Some("11.0.61030.0"), old_dir.as_deref()),
            program("Microsoft Visual C++ 2012 Redistributable (x86) - 11.0.61030", Some("11.0.61030.0"), None),
            program("Microsoft Visual C++ 2010  x64 Redistributable - 10.0.40219", Some("10.0.40219"), None),
            program("Microsoft Visual C++ 2010  x86 Redistributable - 10.0.40219", Some("10.0.40219"), None),
        ];
        let (_, matches) = match_catalog(&catalog, &installed, &[], &HardwareInfo::empty());

        assert_eq!(matches["vcredist-x64"].version.as_deref(), Some("14.52.37029.0"), "{:?}", matches["vcredist-x64"]);
        assert_eq!(matches["vcredist-x86"].version.as_deref(), Some("14.52.37029.0"), "{:?}", matches["vcredist-x86"]);
        assert_eq!(matches["vcredist-2013-x64"].version.as_deref(), Some("12.0.40664.0"), "{:?}", matches["vcredist-2013-x64"]);
        assert_eq!(matches["vcredist-2013-x86"].version.as_deref(), Some("12.0.40664.0"), "{:?}", matches["vcredist-2013-x86"]);
        assert!(matches["vcredist-2012-x64"].name.as_deref().unwrap_or("").contains("(x64)"));
        assert!(matches["vcredist-2012-x86"].name.as_deref().unwrap_or("").contains("(x86)"));
        assert!(matches["vcredist-2010-x64"].name.as_deref().unwrap_or("").contains("x64"));
        assert!(matches["vcredist-2010-x86"].name.as_deref().unwrap_or("").contains("x86"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn exe_fallback_finds_installed_app() {
        let root = std::env::temp_dir().join(format!("uh-match-exe-{}", std::process::id()));
        let app = root.join("Opera");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("opera.exe"), b"x").unwrap();
        let catalog = Catalog::from_json_str(crate::catalog::BUILTIN_CATALOG).unwrap();
        let installed = vec![program("Opera Browser (unknown name)", Some("142.0"), Some(&app.to_string_lossy()))];
        let (matches, _) = match_catalog(&catalog, &installed, &[], &HardwareInfo::empty());
        assert!(matches["opera"].installed);
        assert!(!matches["opera-gx"].installed);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn cache_roundtrip() {
        let root = std::env::temp_dir().join(format!("uh-scan-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        let mut report = ScanReport::empty();
        report.scanned_at = now_iso();
        report.hardware.cpu.name = "Test CPU".into();
        save_scan_cache(&paths, &report).unwrap();
        let loaded = load_scan_cache(&paths).unwrap();
        assert_eq!(loaded.hardware.cpu.name, "Test CPU");
        let _ = std::fs::remove_dir_all(root);
    }

    /// Живой скан и матчинг: cargo test -p utilhelp-core scan_live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn scan_live() {
        let catalog = Catalog::from_json_str(crate::catalog::BUILTIN_CATALOG).unwrap();
        let started = std::time::Instant::now();
        let report = scan_system(&catalog);
        let elapsed = started.elapsed();
        let installed_programs = report.programs.values().filter(|m| m.installed).count();
        let installed_drivers = report.drivers.values().filter(|m| m.installed).count();
        println!(
            "scan in {:?}: {} registry programs, {} drivers, {} catalog programs installed, {} catalog drivers installed",
            elapsed,
            report.installed_programs.len(),
            report.installed_drivers.len(),
            installed_programs,
            installed_drivers
        );
        println!("hardware: {}", serde_json::to_string(&report.hardware).unwrap());
        for (id, m) in &report.programs {
            if m.installed {
                println!("  program {id}: {:?} {:?}", m.name, m.version);
            }
        }
        for (id, m) in &report.drivers {
            if m.installed {
                println!("  driver {id}: {:?} {:?}", m.name, m.version);
            }
        }
        assert!(!report.installed_programs.is_empty());
        assert!(!report.hardware.cpu.name.is_empty());
        assert!(elapsed.as_secs() < 5, "скан должен быть быстрым");
    }
}
