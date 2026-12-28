use super::{get_cached, make_release, source_key, Discovery};
use crate::error::{Result, UtilError};
use crate::model::{CatalogItem, ResolvedRelease};
use crate::util::normalize_sha256;
use regex::Regex;
use serde_yaml::Value;
use std::cmp::Ordering;

/// WinGet-манифест из microsoft/winget-pkgs: версия через GitHub contents API
/// (HTML-дерево как fallback), установщик — из `<id>.installer.yaml`.
pub async fn resolve(
    discovery: &Discovery,
    item: &CatalogItem,
    package_id: &str,
    arch: &str,
    installer_type: Option<&str>,
    index: usize,
    force: bool,
) -> Result<ResolvedRelease> {
    let manifest_path = winget_manifest_path(package_id)?;
    let (version, list_stale) = latest_version(discovery, item, package_id, &manifest_path, index, force).await?;

    let file_id = package_id.replace(' ', "");
    let yaml_url = format!(
        "https://raw.githubusercontent.com/microsoft/winget-pkgs/master/{manifest_path}/{version}/{file_id}.installer.yaml"
    );
    let key = source_key(item, index, &format!("winget-yaml:{package_id}:{version}"));
    let yaml_text = get_cached(discovery, &key, &yaml_url, force).await?;
    let parsed = parse_installer_yaml(&yaml_text.body, &version)?;

    let picked = pick_installer(&parsed, arch, installer_type)
        .ok_or_else(|| UtilError::Data(format!("WinGet {package_id} {version}: нет подходящего установщика для {arch}")))?;

    make_release(
        item,
        "winget",
        Some(version),
        picked.url.clone(),
        picked.filename.clone(),
        None,
        picked.sha256.clone(),
        list_stale || yaml_text.stale,
        Some(format!("WinGet · {package_id}")),
    )
}

/// manifests/<первая буква>/<Publisher>/<Package>/<...>
pub fn winget_manifest_path(package_id: &str) -> Result<String> {
    let parts: Vec<&str> = package_id.split('.').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 {
        return Err(UtilError::Data(format!("некорректный WinGet id: {package_id}")));
    }
    let first = parts[0]
        .chars()
        .next()
        .map(|c| c.to_ascii_lowercase().to_string())
        .unwrap_or_default();
    let rest = parts.join("/");
    Ok(format!("manifests/{first}/{rest}"))
}

async fn latest_version(
    discovery: &Discovery,
    item: &CatalogItem,
    package_id: &str,
    manifest_path: &str,
    index: usize,
    force: bool,
) -> Result<(String, bool)> {
    // Сначала HTML-дерево репозитория: у GitHub API жёсткий лимит 60 запросов/час
    // без токена, а каталог содержит десятки WinGet-пакетов.
    let html_url = format!("https://github.com/microsoft/winget-pkgs/tree/master/{manifest_path}");
    let key_html = source_key(item, index, &format!("winget-versions-html:{package_id}"));
    if let Ok(html) = get_cached(discovery, &key_html, &html_url, force).await {
        let versions = parse_html_versions(&html.body, manifest_path);
        if let Some(best) = pick_highest(&versions) {
            return Ok((best, html.stale));
        }
    }

    // Fallback: GitHub contents API (может быть ограничен rate limit).
    let api_url = format!("https://api.github.com/repos/microsoft/winget-pkgs/contents/{manifest_path}");
    let key = source_key(item, index, &format!("winget-versions:{package_id}"));
    let api = get_cached(discovery, &key, &api_url, force).await?;
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&api.body)
        && let Some(entries) = value.as_array() {
            let versions: Vec<String> = entries
                .iter()
                .filter(|e| e.get("type").and_then(|t| t.as_str()) == Some("dir"))
                .filter_map(|e| e.get("name").and_then(|n| n.as_str()))
                .filter(|name| looks_like_version(name))
                .map(|s| s.to_string())
                .collect();
            if let Some(best) = pick_highest(&versions) {
                return Ok((best, api.stale));
            }
        }
    Err(UtilError::NotFound(format!("WinGet {package_id}: не найдены версии")))
}

/// Версии из HTML-дерева GitHub только для текущего пути манифеста.
/// На странице есть и блоки рекомендаций с чужими пакетами — их отбрасываем.
fn parse_html_versions(html: &str, manifest_path: &str) -> Vec<String> {
    let prefix = regex::escape(manifest_path);
    let pattern = format!(r#""name":"([^"]+)","path":"{prefix}/[^"]+","contentType":"directory""#);
    let Ok(re) = Regex::new(&pattern) else {
        return Vec::new();
    };
    re.captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
        .filter(|name| looks_like_version(name))
        .collect()
}

fn looks_like_version(name: &str) -> bool {
    let mut parts = name.split('.');
    let first = parts.next().unwrap_or("");
    let second = parts.next().unwrap_or("");
    let dotted = !first.is_empty()
        && first.chars().all(|c| c.is_ascii_digit())
        && !second.is_empty()
        && second.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
        && !name.eq_ignore_ascii_case("beta");
    // Некоторые пакеты WinGet версионируются датой: 2026-10-15.
    dotted || chrono::NaiveDate::parse_from_str(name, "%Y-%m-%d").is_ok()
}

fn pick_highest(versions: &[String]) -> Option<String> {
    let mut best: Option<&String> = None;
    for v in versions {
        match best {
            None => best = Some(v),
            Some(current) => {
                if crate::version::compare(v, current) == Some(Ordering::Greater) {
                    best = Some(v);
                }
            }
        }
    }
    best.cloned()
}

#[derive(Clone, Debug)]
struct InstallerEntry {
    architecture: String,
    installer_type: Option<String>,
    scope: Option<String>,
    url: String,
    sha256: Option<String>,
    filename: Option<String>,
    locale: Option<String>,
}

fn parse_installer_yaml(text: &str, version: &str) -> Result<Vec<InstallerEntry>> {
    let value: Value = serde_yaml::from_str(text)
        .map_err(|e| UtilError::Data(format!("не удалось разобрать installer.yaml: {e}")))?;
    let list = value
        .get("Installers")
        .and_then(Value::as_sequence)
        .ok_or_else(|| UtilError::Data("в installer.yaml нет Installers".into()))?;
    let mut entries = Vec::new();
    for item in list {
        let url = get_str(item, "InstallerUrl");
        let Some(url) = url else { continue };
        let architecture = get_str(item, "Architecture").unwrap_or_else(|| "neutral".to_string());
        let sha256 = get_str(item, "InstallerSha256").and_then(|s| normalize_sha256(&s));
        let filename = get_str(item, "InstallerFileName").or_else(|| super::filename_from_url(&url));
        let filename = filename.map(|name| {
            if name.contains('.') {
                name
            } else {
                let ext = match get_str(item, "InstallerType").unwrap_or_default().to_ascii_lowercase().as_str() {
                    "msi" | "wix" | "burn" | "msix" => "msi",
                    _ => "exe",
                };
                format!("{name}.{ext}")
            }
        });
        let _ = version;
        entries.push(InstallerEntry {
            architecture,
            installer_type: get_str(item, "InstallerType"),
            scope: get_str(item, "Scope"),
            url,
            sha256,
            filename,
            locale: get_str(item, "InstallerLocale"),
        });
    }
    if entries.is_empty() {
        return Err(UtilError::Data("в installer.yaml нет установщиков с InstallerUrl".into()));
    }
    Ok(entries)
}

fn get_str(value: &Value, key: &str) -> Option<String> {
    match value.get(key)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn pick_installer<'a>(entries: &'a [InstallerEntry], arch: &str, installer_type: Option<&str>) -> Option<&'a InstallerEntry> {
    let want_arch = arch.to_ascii_lowercase();
    let want_type = installer_type.map(|s| s.to_ascii_lowercase());
    let mut best: Option<(&InstallerEntry, i32)> = None;
    for entry in entries {
        let etype = entry.installer_type.clone().unwrap_or_default().to_ascii_lowercase();
        let earch = entry.architecture.to_ascii_lowercase();
        let mut score = 0i32;

        if let Some(want) = &want_type {
            if &etype == want {
                score += 200;
            } else {
                // Другие типы установщиков допустимы, но штрафуются.
                score -= 60;
            }
        }
        // zip/portable — не установщики; используем только если больше ничего нет.
        if matches!(etype.as_str(), "zip" | "portable") {
            score -= 150;
        } else if etype.is_empty() {
            score += 5;
        } else {
            score += 30;
        }

        if earch == want_arch {
            score += 100;
        } else if earch == "neutral" {
            score += 40;
        } else {
            // Чужая архитектура (например x86 при запросе x64) штрафуется: она не должна
            // обгонять нейтральный установщик или выбираться при отсутствии точной.
            score -= 80;
        }

        match entry.scope.as_deref().map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("user") => score += 15,
            Some("machine") => score += 5,
            _ => {}
        }
        if entry.locale.as_deref().map(|l| l.eq_ignore_ascii_case("en-us")).unwrap_or(false) {
            score += 2;
        }
        if crate::util::validate_https_download_url(&entry.url).is_err() {
            continue;
        }
        match best {
            None => best = Some((entry, score)),
            Some((_, best_score)) if score > best_score => best = Some((entry, score)),
            _ => {}
        }
    }
    best.map(|(entry, _)| entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    const YAML: &str = r#"
PackageIdentifier: Google.Chrome
PackageVersion: 159.0.8154.113
Installers:
- Architecture: x86
  InstallerUrl: https://dl.google.com/dl/chrome/install/googlechromestandaloneenterprise.msi
  InstallerSha256: 5181ED98313DE8EAE98EECC4F9CEA03AD9FC66FADD7237B0D9C881E9090DB3A3
- Architecture: x64
  Scope: machine
  InstallerType: wix
  InstallerUrl: https://dl.google.com/dl/chrome/install/googlechromestandaloneenterprise64.msi
  InstallerSha256: 530D3DEB436DDA7D8F83C03A86043B31023D1DFF9F853000916467630A3FE6B9
- Architecture: x64
  Scope: user
  InstallerType: exe
  InstallerUrl: https://example.com/chrome-user.exe
  InstallerSha256: AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA
"#;

    #[test]
    fn builds_manifest_path() {
        assert_eq!(winget_manifest_path("Google.Chrome").unwrap(), "manifests/g/Google/Chrome");
        assert_eq!(winget_manifest_path("7zip.7zip").unwrap(), "manifests/7/7zip/7zip");
        assert_eq!(winget_manifest_path("Microsoft.VCRedist.2015+.x64").unwrap(), "manifests/m/Microsoft/VCRedist/2015+/x64");
        assert!(winget_manifest_path("bad").is_err());
    }

    #[test]
    fn picks_user_exe_for_requested_type() {
        let entries = parse_installer_yaml(YAML, "159.0.8154.113").unwrap();
        let exe = pick_installer(&entries, "x64", Some("exe")).unwrap();
        assert_eq!(exe.url, "https://example.com/chrome-user.exe");
        let msi = pick_installer(&entries, "x64", Some("msi")).unwrap();
        // Без фильтра предпочитается пользовательская установка (exe, scope=user).
        let any = pick_installer(&entries, "x64", None).unwrap();
        assert_eq!(any.url, "https://example.com/chrome-user.exe");
        // Без scope-бонуса MSI выбирается, если exe-варианта нет.
        let only_msi = entries.iter().filter(|e| e.url.ends_with(".msi")).cloned().collect::<Vec<_>>();
        let picked = pick_installer(&only_msi, "x64", None).unwrap();
        assert_eq!(picked.url, "https://dl.google.com/dl/chrome/install/googlechromestandaloneenterprise64.msi");
        assert_eq!(picked.sha256.as_deref(), Some("530d3deb436dda7d8f83c03a86043b31023d1dff9f853000916467630a3fe6b9"));
        let _ = msi;
    }

    #[test]
    fn x86_never_gets_bonus_for_x64_request() {
        let entries = vec![
            InstallerEntry {
                architecture: "x86".into(),
                installer_type: Some("wix".into()),
                scope: None,
                url: "https://example.com/x86.msi".into(),
                sha256: None,
                filename: None,
                locale: None,
            },
            InstallerEntry {
                architecture: "neutral".into(),
                installer_type: Some("wix".into()),
                scope: None,
                url: "https://example.com/neutral.msi".into(),
                sha256: None,
                filename: None,
                locale: None,
            },
        ];
        assert_eq!(pick_installer(&entries, "x64", None).unwrap().url, "https://example.com/neutral.msi");
        let x64 = InstallerEntry {
            architecture: "x64".into(),
            installer_type: Some("wix".into()),
            scope: None,
            url: "https://example.com/x64.msi".into(),
            sha256: None,
            filename: None,
            locale: None,
        };
        assert_eq!(pick_installer(&[entries[0].clone(), x64], "x64", None).unwrap().url, "https://example.com/x64.msi");
    }

    #[test]
    fn filters_versions_and_picks_highest() {
        assert!(looks_like_version("159.0.8154.113"));
        assert!(looks_like_version("2026-10-15"));
        assert!(!looks_like_version("Beta"));
        assert!(!looks_like_version("Dev"));
        assert!(!looks_like_version("1"));
        assert!(!looks_like_version("2026-13-99"));
        assert_eq!(pick_highest(&["1.2.0".into(), "1.10.0".into(), "1.9.9".into()]).as_deref(), Some("1.10.0"));
    }

    #[test]
    fn parses_html_version_listing_only_for_current_package() {
        let html = r#"{"name":"4.7.3","path":"manifests/j/JAMSoftware/TreeSize/Free/4.7.3","contentType":"directory"},{"name":"4.8.1.610","path":"manifests/j/JAMSoftware/TreeSize/Free/4.8.1.610","contentType":"directory"},{"name":"9.5","path":"manifests/j/JAMSoftware/TreeSize/Professional/9.5","contentType":"directory"},{"name":"Beta","path":"manifests/j/JAMSoftware/TreeSize/Free/Beta","contentType":"directory"}"#;
        let versions = parse_html_versions(html, "manifests/j/JAMSoftware/TreeSize/Free");
        assert_eq!(versions, vec!["4.7.3", "4.8.1.610"]);
        assert_eq!(pick_highest(&versions).as_deref(), Some("4.8.1.610"));
        let dated = r#"{"name":"2026-10-15","path":"manifests/m/Microsoft/Sysinternals/Suite/2026-10-15","contentType":"directory"}"#;
        assert_eq!(parse_html_versions(dated, "manifests/m/Microsoft/Sysinternals/Suite"), vec!["2026-10-15"]);
    }

    #[test]
    fn parses_html_version_listing() {
        let html = r#"{"name":"159.0.8154.108","path":"manifests/g/Google/Chrome/159.0.8154.108","contentType":"directory"},{"name":"159.0.8154.113","path":"manifests/g/Google/Chrome/159.0.8154.113","contentType":"directory"},{"name":"Beta","path":"manifests/g/Google/Chrome/Beta","contentType":"directory"}"#;
        let versions = parse_html_versions(html, "manifests/g/Google/Chrome");
        assert_eq!(pick_highest(&versions).as_deref(), Some("159.0.8154.113"));
    }
}
