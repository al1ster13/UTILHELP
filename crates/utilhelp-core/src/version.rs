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

/// Сравнение «человеческих» версий: 26.06 == 26.6, 1.0 < 1.0.1, 8.9.9.1 > 8.9.9,
/// 1.0.0-beta.2 < 1.0.0, 1.0.0-beta.11 > 1.0.0-beta.2.
/// Возвращает None, если в строках нет цифр (например, "latest").
pub fn compare(left: &str, right: &str) -> Option<Ordering> {
    if !left.chars().any(|c| c.is_ascii_digit()) || !right.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let (base_a, pre_a) = split_version(left);
    let (base_b, pre_b) = split_version(right);
    let ord = compare_numeric_base(&base_a, &base_b);
    if ord != Ordering::Equal {
        return Some(ord);
    }
    Some(compare_prerelease(&pre_a, &pre_b))
}

/// Разбирает строку на числовую базу и явный pre-release суффикс.
/// Скобки/даты в скобках (`31.0.15.1234 (2025-05-01)`) и суффиксы архитектуры (`1.2.3 (x64)`)
/// к pre-release не относятся.
fn split_version(input: &str) -> (String, Option<String>) {
    let trimmed = input.trim().trim_start_matches(['v', 'V']);
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            break;
        }
        i += 1;
    }
    let base_start = i;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            i += 1;
        } else if matches!(bytes[i], b'.' | b'_') && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
            i += 2;
        } else {
            break;
        }
    }
    let base = trimmed[base_start..i].replace('_', ".");
    if base.is_empty() {
        return (normalize_version(input), trailing_prerelease(trimmed));
    }
    (base, trailing_prerelease(&trimmed[i..]))
}

/// Явный pre-release маркер сразу после числовой базы:
/// `-alpha`/`-beta`/`-rc`/`-pre`/`-preview` (и любой `-буква` без пробела/скобок),
/// либо слитные буквы `1.0.0beta1` (не `x64`/`win`/`arm`).
fn trailing_prerelease(rest: &str) -> Option<String> {
    // Пробел перед пояснением (`1.2.3 (x64)`) означает, что суффикса версии нет.
    if rest.starts_with([' ', '\t']) {
        return None;
    }
    let rest = rest.trim_start();
    if rest.is_empty() || rest.starts_with('(') {
        return None;
    }
    if let Some(after_dash) = rest.strip_prefix('-') {
        if after_dash.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return Some(rest.to_string());
        }
        return None;
    }
    let lower = rest.to_ascii_lowercase();
    for tag in ["alpha", "beta", "rc", "preview", "pre", "dev", "nightly"] {
        if let Some(tail) = lower.strip_prefix(tag)
            && (tail.is_empty() || tail.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == '-')) {
                // Сохраняем тег целиком (`beta1`), чтобы `alpha1` и `beta1` различались.
                return Some(rest.to_string());
            }
    }
    None
}

fn compare_numeric_base(a: &str, b: &str) -> Ordering {
    let ta = tokenize(a);
    let tb = tokenize(b);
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
            return ord;
        }
    }
    Ordering::Equal
}

fn compare_prerelease(a: &Option<String>, b: &Option<String>) -> Ordering {
    match (a, b) {
        (None, None) => Ordering::Equal,
        // Релиз без суффикса старше pre-release с тем же числовым ядром.
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(a), Some(b)) => {
            let ta = tokenize(a);
            let tb = tokenize(b);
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
                    return ord;
                }
            }
            Ordering::Equal
        }
    }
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

    #[test]
    fn compares_prerelease_tags() {
        assert_eq!(compare("1.0.0", "1.0.0-beta.1"), Some(Ordering::Greater));
        assert_eq!(compare("1.0.0-beta.11", "1.0.0-beta.2"), Some(Ordering::Greater));
        assert_eq!(compare("1.0.0-rc.1", "1.0.0-rc.2"), Some(Ordering::Less));
        assert_eq!(compare("1.0.0beta1", "1.0.0"), Some(Ordering::Less));
        assert_eq!(compare("v2.0.0-alpha.1", "2.0.0-beta.1"), Some(Ordering::Less));
        assert_eq!(compare("2.10.0-beta", "2.9.9"), Some(Ordering::Greater));
        assert!(is_newer(Some("1.0.0"), Some("1.0.0-beta.1")));
        assert!(!is_newer(Some("1.0.0-beta.1"), Some("1.0.0")));

        // Даты в скобках, архитектура и четырёхкомпонентные версии драйверов — не pre-release.
        assert_eq!(
            compare("31.0.15.1234 (2025-05-01)", "31.0.15.1234"),
            Some(Ordering::Equal)
        );
        assert_eq!(compare("1.2.3 (x64)", "1.2.3"), Some(Ordering::Equal));
        assert_eq!(compare("10.0.19041.1", "10.0.19041.1"), Some(Ordering::Equal));
        assert_eq!(compare("2026.12.29", "2026.12.28"), Some(Ordering::Greater));
        assert_eq!(compare("1.2.4-beta", "1.2.3"), Some(Ordering::Greater));
        assert_eq!(compare("1.2.3", "1.2.3-rc.1"), Some(Ordering::Greater));
        assert_eq!(compare("utilhelp-1.2.3-beta.1", "1.2.3-alpha.9"), Some(Ordering::Greater));
    }
}
