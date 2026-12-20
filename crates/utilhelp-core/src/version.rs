use regex::Regex;
use std::cmp::Ordering;
use std::sync::LazyLock;

static VERSION_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(\d+(?:[._]\d+)*)").unwrap());

/// Извлекает версию из тега или имени файла: `v8.9.9.1` → `8.9.9.1`, `utilhelp-1.1` → `1.1`.
pub fn normalize_version(input: &str) -> String {
    let trimmed = input.trim().trim_start_matches(['v', 'V']);
    if let Some(caps) = VERSION_TOKEN.captures(trimmed) {
        return caps[1].replace('_', ".");
    }
    trimmed.to_ascii_lowercase()
}

/// Сравнение «человеческих» версий: 26.06 == 26.6, 1.0 < 1.0.1, 8.9.9.1 > 8.9.9.
/// Возвращает None, если в строках нет цифр (например, "latest").
pub fn compare(left: &str, right: &str) -> Option<Ordering> {
    let a = normalize_version(left);
    let b = normalize_version(right);
    if !a.chars().any(|c| c.is_ascii_digit()) || !b.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let ta = tokenize(&a);
    let tb = tokenize(&b);
    let len = ta.len().max(tb.len());
    for i in 0..len {
        let x = ta.get(i).cloned().unwrap_or(Token::Num(0));
        let y = tb.get(i).cloned().unwrap_or(Token::Num(0));
        let ord = match (x, y) {
            (Token::Num(a), Token::Num(b)) => a.cmp(&b),
            (Token::Num(_), Token::Text(_)) => Ordering::Greater,
            (Token::Text(_), Token::Num(_)) => Ordering::Less,
            (Token::Text(a), Token::Text(b)) => a.cmp(&b),
        };
        if ord != Ordering::Equal {
            return Some(ord);
        }
    }
    Some(Ordering::Equal)
}

#[derive(Clone, Debug)]
enum Token {
    Num(u64),
    Text(String),
}

fn tokenize(value: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut numeric = false;
    let mut started = false;
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            let is_num = ch.is_ascii_digit();
            if started && is_num != numeric {
                out.push(finish_token(&current, numeric));
                current.clear();
            }
            current.push(ch);
            numeric = is_num;
            started = true;
        } else if started && !current.is_empty() {
            out.push(finish_token(&current, numeric));
            current.clear();
            started = false;
        }
    }
    if !current.is_empty() {
        out.push(finish_token(&current, numeric));
    }
    out
}

fn finish_token(text: &str, numeric: bool) -> Token {
    if numeric {
        Token::Num(text.parse::<u64>().unwrap_or(u64::MAX))
    } else {
        Token::Text(text.to_ascii_lowercase())
    }
}

/// True, если latest новее installed. None (неизвестная версия) → false.
pub fn is_newer(latest: Option<&str>, installed: Option<&str>) -> bool {
    match (latest, installed) {
        (Some(l), Some(i)) => compare(l, i) == Some(Ordering::Greater),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_versions_from_tags_and_names() {
        assert_eq!(normalize_version("v8.9.9.1"), "8.9.9.1");
        assert_eq!(normalize_version("utilhelp-1.1"), "1.1");
        assert_eq!(normalize_version("26.06"), "26.06");
        assert_eq!(normalize_version("release-4.16"), "4.16");
        assert_eq!(normalize_version("latest"), "latest");
    }

    #[test]
    fn compares_human_versions() {
        assert_eq!(compare("26.06", "26.6"), Some(Ordering::Equal));
        assert_eq!(compare("1.0.1", "1.0"), Some(Ordering::Greater));
        assert_eq!(compare("8.9.9.1", "8.9.9"), Some(Ordering::Greater));
        assert_eq!(compare("v4.13", "4.16"), Some(Ordering::Less));
        assert_eq!(compare("159.0.8154.113", "159.0.8154.108"), Some(Ordering::Greater));
        assert_eq!(compare("latest", "1.0"), None);
        assert!(!is_newer(Some("latest"), Some("1.0")));
        assert!(!is_newer(None, Some("1.0")));
        assert!(is_newer(Some("5.3.1"), Some("5.3.0")));
    }
}
