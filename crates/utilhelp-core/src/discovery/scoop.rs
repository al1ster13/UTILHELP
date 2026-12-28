use super::{filename_from_url, get_cached, make_release, source_key, Discovery};
use crate::error::{Result, UtilError};
use crate::model::{CatalogItem, ResolvedRelease};
use crate::util::normalize_sha256;
use regex::Regex;
use serde_json::Value;

/// Scoop-манифест: версия, URL и SHA-256 из architecture.<arch>.
pub async fn resolve(
    discovery: &Discovery,
    item: &CatalogItem,
    bucket: &str,
    manifest: &str,
    arch: &str,
    installer_pattern: Option<&str>,
    index: usize,
    force: bool,
) -> Result<ResolvedRelease> {
    let url = format!("https://raw.githubusercontent.com/ScoopInstaller/{bucket}/master/bucket/{manifest}.json");
    let key = source_key(item, index, &format!("scoop:{bucket}:{manifest}"));
    let text = get_cached(discovery, &key, &url, force).await?;
    let value: Value = serde_json::from_str(&text.body)
        .map_err(|e| UtilError::Data(format!("Scoop {bucket}/{manifest}: некорректный JSON: {e}")))?;
    let version = value.get("version").and_then(Value::as_str).map(|s| s.to_string());
    let installer_re = match installer_pattern {
        Some(pattern) => Some(
            Regex::new(pattern)
                .map_err(|e| UtilError::Data(format!("некорректный installer regex у {}: {e}", item.id)))?,
        ),
        None => None,
    };

    let candidates = collect_candidates(&value, arch);
    let Some((clean_url, hash)) = choose_candidate(&candidates, installer_re.as_ref()) else {
        return Err(UtilError::Data(format!(
            "Scoop {bucket}/{manifest}: нет URL установщика для {arch}"
        )));
    };

    let sha256 = hash.as_deref().and_then(normalize_scoop_hash);
    let filename = filename_from_url(&clean_url);
    make_release(
        item,
        "scoop",
        version,
        clean_url,
        filename,
        None,
        sha256,
        text.stale,
        Some(format!("Scoop · {bucket}/{manifest}")),
    )
}

/// Выбор URL из манифеста: сначала по installer-regex, при его отсутствии — первый валидный.
/// Fallback нужен, когда Scoop меняет формат архива (например, .7z на .zip).
fn choose_candidate(
    candidates: &[(String, Option<String>)],
    installer_re: Option<&Regex>,
) -> Option<(String, Option<String>)> {
    let valid = |raw_url: &str| {
        let clean = strip_scoop_suffix(raw_url);
        crate::util::validate_https_download_url(&clean).ok().map(|_| clean)
    };
    if let Some(re) = installer_re {
        for (raw_url, hash) in candidates {
            if let Some(clean) = valid(raw_url)
                && re.is_match(&clean) {
                    return Some((clean, hash.clone()));
                }
        }
    }
    for (raw_url, hash) in candidates {
        if let Some(clean) = valid(raw_url) {
            return Some((clean, hash.clone()));
        }
    }
    None
}

fn strip_scoop_suffix(url: &str) -> String {
    url.split('#').next().unwrap_or(url).trim().to_string()
}

fn normalize_scoop_hash(hash: &str) -> Option<String> {
    let trimmed = hash.trim();
    let without = trimmed
        .strip_prefix("sha256:")
        .or_else(|| trimmed.strip_prefix("SHA256:"))
        .unwrap_or(trimmed);
    normalize_sha256(without)
}

fn collect_candidates(value: &Value, preferred_arch: &str) -> Vec<(String, Option<String>)> {
    // Не подставляем arm64 вместо x64/x86 и наоборот: иначе на обычном ПК скачается чужой бинарник.
    let arch_key = preferred_arch.to_ascii_lowercase();
    let order: Vec<String> = match arch_key.trim() {
        "x64" | "64bit" | "amd64" | "" => vec!["64bit".to_string()],
        "x86" | "32bit" | "i686" => vec!["32bit".to_string()],
        "arm64" | "aarch64" => vec!["arm64".to_string()],
        other => vec![other.to_string()],
    };
    let mut out = Vec::new();
    // Сначала выбранная архитектура, затем остальные.
    for arch in &order {
        let Some(entry) = value.get("architecture").and_then(|a| a.get(arch)) else { continue };
        if let Some(urls) = entry.get("url") {
            let hashes = entry.get("hash");
            match urls {
                Value::String(s) => out.push((s.clone(), hashes.and_then(|h| h.as_str()).map(|s| s.to_string()))),
                Value::Array(arr) => {
                    for (i, u) in arr.iter().enumerate() {
                        if let Some(s) = u.as_str() {
                            let hash = match hashes {
                                Some(Value::Array(hs)) => hs.get(i).and_then(|h| h.as_str()).map(|s| s.to_string()),
                                Some(Value::String(h)) => Some(h.clone()),
                                _ => None,
                            };
                            out.push((s.to_string(), hash));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    // Некоторые манифесты хранят URL верхнего уровня.
    if let Some(url) = value.get("url").and_then(Value::as_str) {
        out.push((url.to_string(), value.get("hash").and_then(Value::as_str).map(|s| s.to_string())));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{
        "version": "5.3.1",
        "architecture": {
            "64bit": {
                "url": "https://downloads.sourceforge.net/project/qbittorrent/qbittorrent-win32/qbittorrent-5.3.1/qbittorrent_5.3.1_x64_setup.exe#/dl",
                "hash": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            }
        }
    }"#;

    #[test]
    fn strips_scoop_suffix_and_hash_prefix() {
        assert_eq!(
            strip_scoop_suffix("https://example.com/a.exe#/dl.7z"),
            "https://example.com/a.exe"
        );
        assert_eq!(
            normalize_scoop_hash(&format!("sha256:{}", "A".repeat(64))),
            Some("a".repeat(64))
        );
        assert_eq!(normalize_scoop_hash("sha1:abc"), None);
    }

    #[test]
    fn collects_arch_candidates_with_hashes() {
        let value: Value = serde_json::from_str(MANIFEST).unwrap();
        let candidates = collect_candidates(&value, "64bit");
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].0.ends_with("qbittorrent_5.3.1_x64_setup.exe#/dl"));
        assert!(candidates[0].1.as_deref().unwrap().starts_with("sha256:"));
    }

    #[test]
    fn falls_back_when_manifest_archive_format_changes() {
        let candidates = vec![(
            "https://github.com/mpv-player/mpv/releases/download/v0.42.0/mpv-v0.42.0-x86_64-w64-mingw32-full.zip".to_string(),
            Some("sha256:".to_string() + &"a".repeat(64)),
        )];
        let old_re = Regex::new(r"mpv\.(x86_64|i686)-.*\.7z$").unwrap();
        let picked = choose_candidate(&candidates, Some(&old_re)).unwrap();
        assert!(picked.0.ends_with(".zip"));
        let new_re = Regex::new(r"mpv\.(x86_64|i686)-.*\.(7z|zip)$").unwrap();
        assert_eq!(choose_candidate(&candidates, Some(&new_re)).unwrap().0, picked.0);
    }

    #[test]
    fn handles_url_arrays_and_aligned_hashes() {
        let value: Value = serde_json::from_str(
            r#"{"architecture":{"64bit":{"url":["https://a.example/app.zip","https://b.example/app-setup.exe"],"hash":["sha256:1111","sha256:2222"]}}}"#,
        )
        .unwrap();
        let candidates = collect_candidates(&value, "64bit");
        assert_eq!(candidates[1].0, "https://b.example/app-setup.exe");
        assert_eq!(candidates[1].1.as_deref(), Some("sha256:2222"));
        let re = Regex::new("setup\\.exe$").unwrap();
        let picked = candidates
            .iter()
            .find(|(u, _)| re.is_match(&strip_scoop_suffix(u)))
            .unwrap();
        assert!(picked.0.ends_with("setup.exe"));
    }

    #[test]
    fn arm64_is_not_substituted_for_x64() {
        let value: Value = serde_json::from_str(
            r#"{"architecture":{"arm64":{"url":"https://example.com/arm64.exe"},"64bit":{"url":"https://example.com/x64.exe"}}}"#,
        )
        .unwrap();
        let candidates = collect_candidates(&value, "x64");
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].0.contains("x64"));

        let arm_only: Value = serde_json::from_str(
            r#"{"architecture":{"arm64":{"url":"https://example.com/arm64.exe"}}}"#,
        )
        .unwrap();
        assert!(collect_candidates(&arm_only, "64bit").is_empty());
    }
}
