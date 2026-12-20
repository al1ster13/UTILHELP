use super::{filename_from_url, get_cached, make_release, source_key, Discovery};
use crate::error::{Result, UtilError};
use crate::model::{CatalogItem, ResolvedRelease};
use crate::util::normalize_sha256;
use serde_json::Value;

/// Универсальный JSON API: значения по путям через точку (`data.latest.version`).
pub async fn resolve(
    discovery: &Discovery,
    item: &CatalogItem,
    url: &str,
    version_path: &str,
    url_path: &str,
    sha256_path: Option<&str>,
    filename_path: Option<&str>,
    index: usize,
    force: bool,
) -> Result<ResolvedRelease> {
    let key = source_key(item, index, &format!("json-api:{url}"));
    let text = get_cached(discovery, &key, url, force).await?;
    let value: Value = serde_json::from_str(&text.body)
        .map_err(|e| UtilError::Data(format!("JSON API {url}: {e}")))?;

    let download_url = json_path(&value, url_path)
        .and_then(value_to_string)
        .ok_or_else(|| UtilError::Data(format!("JSON API: нет поля {url_path}")))?;
    let version = json_path(&value, version_path).and_then(value_to_string);
    let sha256 = sha256_path
        .and_then(|path| json_path(&value, path))
        .and_then(value_to_string)
        .and_then(|s| normalize_sha256(&s));
    let filename = filename_path
        .and_then(|path| json_path(&value, path))
        .and_then(value_to_string)
        .or_else(|| filename_from_url(&download_url));

    make_release(
        item,
        "json_api",
        version,
        download_url,
        filename,
        None,
        sha256,
        text.stale,
        Some("JSON API".to_string()),
    )
}

fn json_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = value;
    for part in path.split('.').filter(|p| !p.is_empty()) {
        if let Ok(index) = part.parse::<usize>() {
            current = current.as_array()?.get(index)?;
        } else {
            current = current.get(part)?;
        }
    }
    Some(current)
}

fn value_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nested_paths() {
        let value: Value = serde_json::from_str(
            r#"{"productVersion":"1.151.0","url":"https://example.com/vscode.exe","sha256hash":"abc","nested":{"list":[{"name":"x"}]}}"#,
        )
        .unwrap();
        assert_eq!(json_path(&value, "productVersion").and_then(value_to_string).as_deref(), Some("1.151.0"));
        assert_eq!(json_path(&value, "nested.list.0.name").and_then(value_to_string).as_deref(), Some("x"));
        assert!(json_path(&value, "missing").is_none());
        assert_eq!(json_path(&value, "nested.list.5.name"), None);
    }
}
