use super::{filename_from_url, get_cached, make_release, source_key, Discovery};
use crate::error::{Result, UtilError};
use crate::model::{CatalogItem, ResolvedRelease};
use regex::Regex;

/// HTML-страница вендора: первое совпадение regex, версия и URL по номерам групп.
pub async fn resolve(
    discovery: &Discovery,
    item: &CatalogItem,
    page_url: &str,
    pattern: &str,
    version_group: Option<usize>,
    url_group: usize,
    filename: Option<&str>,
    index: usize,
    force: bool,
) -> Result<ResolvedRelease> {
    let re = Regex::new(pattern)
        .map_err(|e| UtilError::Data(format!("некорректный HTML regex у {}: {e}", item.id)))?;
    let key = source_key(item, index, &format!("html:{page_url}"));
    let text = get_cached(discovery, &key, page_url, force).await?;
    let caps = re
        .captures(&text.body)
        .ok_or_else(|| UtilError::Data(format!("HTML {}: шаблон не найден", short_url(page_url))))?;

    let version = version_group
        .filter(|g| *g > 0)
        .and_then(|g| caps.get(g))
        .map(|m| m.as_str().trim().to_string())
        .filter(|v| !v.is_empty());

    let raw_url = if url_group == 0 {
        caps.get(0).map(|m| m.as_str().to_string())
    } else {
        caps.get(url_group).map(|m| m.as_str().to_string())
    }
    .ok_or_else(|| UtilError::Data(format!("HTML {}: нет группы URL {url_group}", short_url(page_url))))?;
    let url = resolve_url(page_url, &raw_url)?;

    let name = filename
        .map(|s| s.to_string())
        .or_else(|| filename_from_url(&url));

    make_release(
        item,
        "html",
        version,
        url,
        name,
        None,
        None,
        text.stale,
        Some(format!("HTML · {}", short_url(page_url))),
    )
}

fn resolve_url(base: &str, raw: &str) -> Result<String> {
    let cleaned = raw
        .trim()
        .replace("&amp;", "&")
        .replace("&#38;", "&")
        .replace("&#x2F;", "/")
        .replace("&#47;", "/");
    if cleaned.starts_with("http://") || cleaned.starts_with("https://") {
        return crate::util::validate_https_download_url(&cleaned).map(|u| u.to_string());
    }
    if let Some(rest) = cleaned.strip_prefix("//") {
        return crate::util::validate_https_download_url(&format!("https://{rest}")).map(|u| u.to_string());
    }
    let base_url = url::Url::parse(base).map_err(|_| UtilError::InvalidUrl(base.to_string()))?;
    let joined = base_url
        .join(&cleaned)
        .map_err(|_| UtilError::InvalidUrl(cleaned.clone()))?;
    crate::util::validate_https_download_url(joined.as_str()).map(|u| u.to_string())
}

fn short_url(raw: &str) -> String {
    url::Url::parse(raw)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_string()))
        .unwrap_or_else(|| raw.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_and_amp_urls() {
        let base = "https://vendor.example/downloads/index.html";
        assert_eq!(resolve_url(base, "files/AppSetup.exe").unwrap(), "https://vendor.example/downloads/files/AppSetup.exe");
        assert_eq!(resolve_url(base, "/cdn/App.exe?a=1&amp;b=2").unwrap(), "https://vendor.example/cdn/App.exe?a=1&b=2");
        assert_eq!(resolve_url(base, "//cdn.example/App.exe").unwrap(), "https://cdn.example/App.exe");
        assert!(resolve_url(base, "javascript:alert(1)").is_err());
        assert!(resolve_url(base, "file:///C:/evil.exe").is_err());
    }

    #[test]
    fn matches_version_and_full_url() {
        let html = r#"<a href="https://us.download.nvidia.com/nvapp/client/11.0.9.603/x64/NVIDIA_app_v11.0.9.603_x64.exe">dl</a>"#;
        let re = Regex::new(r"https://us\.download\.nvidia\.com/nvapp/client/([\d.]+)/x64/NVIDIA_app_v[\d.]+_x64\.exe").unwrap();
        let caps = re.captures(html).unwrap();
        assert_eq!(caps.get(1).unwrap().as_str(), "11.0.9.603");
        assert_eq!(caps.get(0).unwrap().as_str(), "https://us.download.nvidia.com/nvapp/client/11.0.9.603/x64/NVIDIA_app_v11.0.9.603_x64.exe");
    }
}
