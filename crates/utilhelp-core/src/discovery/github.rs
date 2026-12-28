use super::{get_cached, make_release, source_key, Discovery};
use crate::error::{Result, UtilError};
use crate::model::{CatalogItem, ResolvedRelease};
use crate::util::{normalize_sha256, now_iso};
use regex::Regex;
use serde_json::Value;

/// GitHub Releases: API `releases/latest`, при ошибке — HTML-страницы релиза.
pub async fn resolve(
    discovery: &Discovery,
    item: &CatalogItem,
    repo: &str,
    asset_pattern: &str,
    tag_pattern: Option<&str>,
    prerelease: bool,
    index: usize,
    force: bool,
) -> Result<ResolvedRelease> {
    let asset_re = Regex::new(asset_pattern)
        .map_err(|e| UtilError::Data(format!("некорректный asset regex у {}: {e}", item.id)))?;
    let tag_re = match tag_pattern {
        Some(pattern) => Some(
            Regex::new(pattern)
                .map_err(|e| UtilError::Data(format!("некорректный tag regex у {}: {e}", item.id)))?,
        ),
        None => None,
    };

    let api_result = resolve_via_api(discovery, item, repo, &asset_re, tag_re.as_ref(), prerelease, index, force).await;
    match api_result {
        Ok(release) if !release.stale => Ok(release),
        Ok(stale_api) => {
            // API ответил из старого кэша (например, 403 rate limit): пробуем свежий HTML.
            match resolve_via_html(discovery, item, repo, &asset_re, tag_re.as_ref(), index, force).await {
                Ok(html) if !html.stale => Ok(html),
                _ => Ok(stale_api),
            }
        }
        Err(api_err) => {
            match resolve_via_html(discovery, item, repo, &asset_re, tag_re.as_ref(), index, force).await {
                Ok(mut release) => {
                    release.note = Some(format!("GitHub HTML (API: {api_err})"));
                    Ok(release)
                }
                Err(html_err) => Err(UtilError::other(format!(
                    "GitHub {repo}: API — {api_err}; HTML — {html_err}"
                ))),
            }
        }
    }
}

async fn resolve_via_api(
    discovery: &Discovery,
    item: &CatalogItem,
    repo: &str,
    asset_re: &Regex,
    tag_re: Option<&Regex>,
    prerelease: bool,
    index: usize,
    force: bool,
) -> Result<ResolvedRelease> {
    let api_url = if prerelease {
        format!("https://api.github.com/repos/{repo}/releases?per_page=10")
    } else {
        format!("https://api.github.com/repos/{repo}/releases/latest")
    };
    let key = source_key(item, index, &format!("github-api:{repo}"));
    let text = get_cached(discovery, &key, &api_url, force).await?;
    let value: Value = serde_json::from_str(&text.body)
        .map_err(|e| UtilError::Data(format!("GitHub API вернул не JSON: {e}")))?;

    let release_value = if prerelease {
        value
            .as_array()
            .and_then(|arr| {
                arr.iter().find(|r| {
                    let draft = r.get("draft").and_then(Value::as_bool).unwrap_or(false);
                    let tag = r.get("tag_name").and_then(Value::as_str).unwrap_or("");
                    !draft && tag_re.map(|re| re.is_match(tag)).unwrap_or(true)
                })
            })
            .ok_or_else(|| UtilError::NotFound(format!("нет подходящего релиза {repo}")))?
    } else {
        if !value.is_object() {
            return Err(UtilError::Data("GitHub API: неожиданный формат ответа".into()));
        }
        &value
    };

    let tag = release_value
        .get("tag_name")
        .and_then(Value::as_str)
        .ok_or_else(|| UtilError::Data("GitHub API: нет tag_name".into()))?;
    let version = version_from_tag(tag, tag_re);
    if let Some(re) = tag_re
        && !re.is_match(tag) {
            return Err(UtilError::Data(format!("тег {tag} не подходит под шаблон")));
        }

    let assets = release_value
        .get("assets")
        .and_then(Value::as_array)
        .ok_or_else(|| UtilError::Data("GitHub API: нет assets".into()))?;
    let mut chosen: Option<&Value> = None;
    for asset in assets {
        let name = asset.get("name").and_then(Value::as_str).unwrap_or("");
        if asset_re.is_match(name) {
            chosen = Some(asset);
            break;
        }
    }
    let asset = chosen.ok_or_else(|| UtilError::Data(format!("нет ассета по шаблону в релизе {tag}")))?;
    let name = asset.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let url = asset
        .get("browser_download_url")
        .and_then(Value::as_str)
        .ok_or_else(|| UtilError::Data("GitHub API: нет browser_download_url".into()))?
        .to_string();
    let size = asset.get("size").and_then(Value::as_u64).filter(|s| *s > 0);
    let sha256 = asset
        .get("digest")
        .and_then(Value::as_str)
        .and_then(normalize_sha256);

    make_release(
        item,
        "github",
        version,
        url,
        Some(name),
        size,
        sha256,
        text.stale,
        Some("GitHub Releases API".to_string()),
    )
}

async fn resolve_via_html(
    discovery: &Discovery,
    item: &CatalogItem,
    repo: &str,
    asset_re: &Regex,
    tag_re: Option<&Regex>,
    index: usize,
    force: bool,
) -> Result<ResolvedRelease> {
    let latest_url = format!("https://github.com/{repo}/releases/latest");
    let key = source_key(item, index, &format!("github-html-latest:{repo}"));
    let latest = get_cached(discovery, &key, &latest_url, force).await?;
    let tag = tag_from_final_url(&latest.final_url)
        .ok_or_else(|| UtilError::Data("не удалось определить тег из редиректа releases/latest".into()))?;
    if let Some(re) = tag_re
        && !re.is_match(&tag) {
            return Err(UtilError::Data(format!("тег {tag} не подходит под шаблон")));
        }
    let version = version_from_tag(&tag, tag_re);
    let encoded_tag: String =
        percent_encoding::utf8_percent_encode(tag.as_str(), percent_encoding::NON_ALPHANUMERIC).to_string();
    let expanded_url = format!("https://github.com/{repo}/releases/expanded_assets/{encoded_tag}");
    let key_assets = source_key(item, index, &format!("github-html-assets:{repo}:{tag}"));
    let assets_text = match get_cached(discovery, &key_assets, &expanded_url, force).await {
        Ok(text) => text,
        Err(_) => latest.clone(),
    };
    let (name, url) = find_asset_in_html(&assets_text.body, repo, &tag, asset_re)
        .ok_or_else(|| UtilError::Data(format!("в HTML релиза {tag} нет подходящего ассета")))?;
    let stale = latest.stale || assets_text.stale;
    make_release(
        item,
        "github",
        version,
        url,
        Some(name),
        None,
        None,
        stale,
        Some(format!("GitHub HTML ({})", now_iso())),
    )
}

fn version_from_tag(tag: &str, tag_re: Option<&Regex>) -> Option<String> {
    if let Some(re) = tag_re
        && let Some(caps) = re.captures(tag)
            && let Some(group) = caps.get(1) {
                return Some(group.as_str().to_string());
            }
    Some(crate::version::normalize_version(tag))
}

fn tag_from_final_url(final_url: &str) -> Option<String> {
    let marker = "/releases/tag/";
    let pos = final_url.find(marker)?;
    let raw = final_url[pos + marker.len()..].split(['?', '#', '/']).next()?;
    let decoded = percent_encoding::percent_decode_str(raw).decode_utf8_lossy().to_string();
    if decoded.is_empty() { None } else { Some(decoded) }
}

/// Ищет ссылку на ассет в HTML (`expanded_assets` или странице релиза).
fn find_asset_in_html(html: &str, repo: &str, tag: &str, asset_re: &Regex) -> Option<(String, String)> {
    // href="/owner/repo/releases/download/<tag>/<encoded-name>"
    let pattern = Regex::new(r#"/releases/download/[^"/]+/([^"?#<>]+)"#).ok()?;
    for caps in pattern.captures_iter(html) {
        let raw_name = &caps[1];
        let decoded = percent_encoding::percent_decode_str(raw_name).decode_utf8_lossy().to_string();
        if !asset_re.is_match(&decoded) {
            continue;
        }
        // В сегментах пути пробел кодируется как %20, а не как '+' (byte_serialize даёт '+').
        // Стандартный набор WHATWG path percent-encode: пробелы, кавычки, скобки и не-ASCII;
        // точки и дефисы остаются читаемыми.
        const PATH_SEGMENT_ENCODE: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
            .add(b' ')
            .add(b'"')
            .add(b'`')
            .add(b'#')
            .add(b'?')
            .add(b'{')
            .add(b'}')
            .add(b'<')
            .add(b'>');
        let encode_segment = |s: &str| {
            percent_encoding::utf8_percent_encode(s, PATH_SEGMENT_ENCODE).to_string()
        };
        let encoded_tag = encode_segment(tag);
        let encoded_name: String = decoded
            .split('/')
            .map(encode_segment)
            .collect::<Vec<_>>()
            .join("/");
        let url = format!("https://github.com/{repo}/releases/download/{encoded_tag}/{encoded_name}");
        return Some((decoded, url));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_tag_from_redirect() {
        assert_eq!(tag_from_final_url("https://github.com/pbatard/rufus/releases/tag/v4.16").as_deref(), Some("v4.16"));
        assert_eq!(tag_from_final_url("https://github.com/a/b/releases/tag/v1.0%2Bbuild").as_deref(), Some("v1.0+build"));
        assert_eq!(tag_from_final_url("https://github.com/a/b/releases"), None);
    }

    #[test]
    fn finds_asset_in_github_html() {
        let html = r#"<a href="/notepad-plus-plus/notepad-plus-plus/releases/download/v8.9.9.1/npp.8.9.9.1.Installer.x64.exe" rel="nofollow">x</a>
                      <a href="/notepad-plus-plus/notepad-plus-plus/releases/download/v8.9.9.1/npp.8.9.9.1.portable.x64.zip">y</a>"#;
        let re = Regex::new(r"(?i)^npp\.[\d.]+\.installer\.x64\.exe$").unwrap();
        let (name, url) = find_asset_in_html(html, "notepad-plus-plus/notepad-plus-plus", "v8.9.9.1", &re).unwrap();
        assert_eq!(name, "npp.8.9.9.1.Installer.x64.exe");
        assert_eq!(url, "https://github.com/notepad-plus-plus/notepad-plus-plus/releases/download/v8.9.9.1/npp.8.9.9.1.Installer.x64.exe");
        let other = Regex::new(r"^nope\.exe$").unwrap();
        assert!(find_asset_in_html(html, "notepad-plus-plus/notepad-plus-plus", "v8.9.9.1", &other).is_none());

        let spaced = r#"<a href="/o/r/releases/download/v1.0/My%20App%20Setup.exe">x</a>"#;
        let re_sp = Regex::new(r"^My App Setup\.exe$").unwrap();
        let (_, url_sp) = find_asset_in_html(spaced, "o/r", "v1.0", &re_sp).unwrap();
        assert_eq!(url_sp, "https://github.com/o/r/releases/download/v1.0/My%20App%20Setup.exe");
    }

    #[test]
    fn version_prefers_capture_group() {
        let re = Regex::new(r"^v(\d+\.\d+\.\d+)$").unwrap();
        assert_eq!(version_from_tag("v1.2.3", Some(&re)).as_deref(), Some("1.2.3"));
        assert_eq!(version_from_tag("release-4.16", None).as_deref(), Some("4.16"));
    }
}
