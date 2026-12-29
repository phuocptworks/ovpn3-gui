//! Danh sách DNS do app quản lý. Không thay route hay DOMAIN-SEARCH.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub const MAX_SITES: usize = 200;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SiteError {
    Invalid,
    Ip,
    Local,
    SingleLabel,
    TooLong,
    PublicSuffix,
    Limit,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteRow {
    pub ascii: String,
    pub display: String,
    pub error: Option<SiteError>,
    pub existing: bool,
    pub overlaps: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeHint {
    pub parent: String,
    pub display: String,
    pub count: usize,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SiteList {
    pub rows: Vec<SiteRow>,
    pub added: usize,
    pub duplicates: usize,
    pub merges: Vec<MergeHint>,
}

/// Bảng bảo thủ, có chủ ý không thay PSL: mọi single label, một số hosting,
/// và nhóm cấp hai phổ biến trước mọi ccTLD hai chữ. Mở rộng bảng bằng test.
pub fn public_suffix(host: &str) -> bool {
    let labels: Vec<_> = host.split('.').collect();
    labels.len() == 1
        || [
            "github.io",
            "vercel.app",
            "web.app",
            "appspot.com",
            "pages.dev",
            "netlify.app",
            "cloudfront.net",
            "azurewebsites.net",
            "blogspot.com",
            "herokuapp.com",
            "workers.dev",
        ]
        .contains(&host)
        || (labels.len() == 2
            && labels[1].len() == 2
            && [
                "com", "net", "org", "gov", "edu", "co", "ac", "info", "name", "int", "biz",
                "health", "pro",
            ]
            .contains(&labels[0]))
}
pub fn unicode(host: &str) -> String {
    idna::domain_to_unicode(host).0
}
pub fn normalize(input: &str) -> Result<String, SiteError> {
    if input.is_empty()
        || input
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(SiteError::Invalid);
    }
    // Tách authority trước URL parser để không cho phép percent escape trong host
    // hoặc URL parser âm thầm bỏ ký tự điều khiển.
    let rest = input.split_once("://").map_or(input, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("");
    if authority.starts_with('[') {
        return Err(SiteError::Ip);
    }
    let host = if let Some((h, port)) = authority.rsplit_once(':') {
        if port.is_empty() || port.parse::<u16>().is_err() {
            return Err(SiteError::Invalid);
        }
        h
    } else {
        authority
    };
    let host = host.strip_prefix("*.").unwrap_or(host);
    let host = host.strip_suffix('.').unwrap_or(host);
    if host.contains('%') {
        return Err(SiteError::Invalid);
    }
    let ascii = idna::domain_to_ascii(host)
        .map_err(|_| SiteError::Invalid)?
        .to_ascii_lowercase();
    if ascii.len() > 253 || ascii.split('.').any(|l| l.len() > 63) {
        return Err(SiteError::TooLong);
    }
    if ascii == "localhost" || ascii == "local" || ascii.ends_with(".local") {
        return Err(SiteError::Local);
    }
    match url::Host::parse(&ascii) {
        Ok(url::Host::Ipv4(_) | url::Host::Ipv6(_)) => return Err(SiteError::Ip),
        Err(_) => return Err(SiteError::Invalid),
        _ => {}
    }
    if !ascii.contains('.') {
        return Err(SiteError::SingleLabel);
    }
    if ascii.split('.').any(|l| {
        l.is_empty()
            || l.starts_with('-')
            || l.ends_with('-')
            || !l.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    }) {
        return Err(SiteError::Invalid);
    }
    if public_suffix(&ascii) {
        return Err(SiteError::PublicSuffix);
    }
    Ok(ascii)
}
pub fn overlap(a: &str, b: &str) -> bool {
    a == b
        || a.strip_suffix(b).is_some_and(|p| p.ends_with('.'))
        || b.strip_suffix(a).is_some_and(|p| p.ends_with('.'))
}
pub fn merge_hints(managed: &[String]) -> Vec<MergeHint> {
    let mut groups: BTreeMap<String, HashSet<&str>> = BTreeMap::new();
    for host in managed {
        let mut parent = host.as_str();
        while let Some((_, tail)) = parent.split_once('.') {
            if public_suffix(tail) {
                break;
            }
            groups.entry(tail.into()).or_default().insert(host);
            parent = tail;
        }
    }
    groups
        .into_iter()
        .filter(|(_, g)| g.len() >= 3)
        .map(|(parent, g)| MergeHint {
            display: unicode(&parent),
            parent,
            count: g.len(),
        })
        .collect()
}
/// Rust là nguồn chuẩn duy nhất cho draft, kể cả thao tác gộp.
pub fn evaluate(
    managed: &[String],
    fixed: &[String],
    paste: &str,
    merge: Option<&str>,
    others: &[(String, Vec<String>)],
) -> SiteList {
    let mut result = SiteList::default();
    let mut seen = HashSet::new();
    for host in fixed {
        if seen.insert(host.clone()) {
            result.rows.push(SiteRow {
                ascii: host.clone(),
                display: unicode(host),
                existing: true,
                error: None,
                overlaps: vec![],
            });
        }
    }
    let mut inputs = managed.to_vec();
    let old_len = inputs.len();
    // Giới hạn số hàng lỗi và kích thước paste để UI không bị giữ bởi đầu vào vô hạn.
    if paste.len() > 64 * 1024 || inputs.len() > MAX_SITES * 2 {
        result.rows.push(SiteRow {
            ascii: String::new(),
            display: String::new(),
            error: Some(SiteError::Limit),
            existing: false,
            overlaps: vec![],
        });
        return result;
    }
    inputs.extend(
        paste
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .filter(|s| !s.is_empty())
            .take(MAX_SITES * 2 + 1)
            .map(str::to_owned),
    );
    for (i, input) in inputs.into_iter().enumerate() {
        let normalized = normalize(&input);
        let (ascii, mut error) = match normalized {
            Ok(h) => (h, None),
            Err(e) => (input.clone(), Some(e)),
        };
        if error.is_none() && !seen.insert(ascii.clone()) {
            if i >= old_len {
                result.duplicates += 1;
            }
            continue;
        }
        if result.rows.iter().filter(|r| r.error.is_none()).count() >= MAX_SITES {
            error = Some(SiteError::Limit);
        }
        if error.is_none() && i >= old_len {
            result.added += 1;
        }
        let overlaps = if error.is_none() {
            others
                .iter()
                .filter(|(_, sites)| sites.iter().any(|s| overlap(&ascii, s)))
                .map(|(n, _)| n.clone())
                .collect()
        } else {
            vec![]
        };
        result.rows.push(SiteRow {
            display: if error.is_none() {
                unicode(&ascii)
            } else {
                input
            },
            ascii,
            error,
            existing: false,
            overlaps,
        });
        if result.rows.len() > MAX_SITES * 2 {
            break;
        }
    }
    let valid: Vec<_> = result
        .rows
        .iter()
        .filter(|r| !r.existing && r.error.is_none())
        .map(|r| r.ascii.clone())
        .collect();
    result.merges = merge_hints(&valid);
    if let Some(parent) = merge.filter(|p| result.merges.iter().any(|m| m.parent == *p)) {
        let mut next: Vec<_> = result
            .rows
            .iter()
            .filter(|r| {
                !r.existing
                    && !(r.error.is_none()
                        && (r.ascii == parent
                            || r.ascii
                                .strip_suffix(parent)
                                .is_some_and(|p| p.ends_with('.'))))
            })
            .map(|r| r.ascii.clone())
            .collect();
        next.push(parent.into());
        return evaluate(&next, fixed, "", None, others);
    }
    result
}
pub fn validated(sites: &[String]) -> Result<Vec<String>, SiteError> {
    if sites.len() > MAX_SITES {
        return Err(SiteError::Limit);
    }
    let mut result = Vec::new();
    for s in sites {
        let s = normalize(s)?;
        if !result.contains(&s) {
            result.push(s);
        }
    }
    Ok(result)
}

// Lexer giữ span để chỉ xóa đúng token được quản lý; quote/comment còn nguyên.
type Token = (usize, usize, String);
type DomainLine = (usize, Vec<Token>);

fn tokens(line: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = line.char_indices().peekable();
    while let Some(&(start, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        if c == '#' || c == ';' {
            break;
        }
        let mut value = String::new();
        let mut end = start;
        let mut quote = None;
        while let Some(&(i, c)) = chars.peek() {
            if quote.is_none() && c.is_whitespace() {
                break;
            }
            chars.next();
            end = i + c.len_utf8();
            if c == '"' || c == '\'' {
                if quote == Some(c) {
                    quote = None;
                } else if quote.is_none() {
                    quote = Some(c);
                } else {
                    value.push(c);
                }
            } else if c == '\\' {
                if let Some((j, c)) = chars.next() {
                    value.push(c);
                    end = j + c.len_utf8();
                }
            } else {
                value.push(c);
            }
        }
        out.push((start, end, value));
    }
    out
}
fn domain_lines(text: &str) -> Vec<DomainLine> {
    let mut block: Option<String> = None;
    let mut result = Vec::new();
    for (i, line) in text.split_inclusive('\n').enumerate() {
        let trim = line.trim();
        if let Some(tag) = &block {
            if trim == format!("</{tag}>") {
                block = None;
            }
            continue;
        }
        if trim.starts_with('<') && trim.ends_with('>') {
            block = Some(trim[1..trim.len() - 1].into());
            continue;
        }
        let fields = tokens(line);
        if fields.len() >= 3
            && fields[0].2.trim_start_matches("--") == "dhcp-option"
            && fields[1].2 == "DOMAIN"
        {
            result.push((i, fields));
        }
    }
    result
}
pub fn domains(text: &str) -> Vec<String> {
    domain_lines(text)
        .into_iter()
        .flat_map(|(_, t)| {
            t.into_iter().skip(2).flat_map(|(_, _, v)| {
                v.split_whitespace()
                    .map(|h| h.to_ascii_lowercase().trim_end_matches('.').to_owned())
                    .collect::<Vec<_>>()
            })
        })
        .collect()
}
pub fn unmanaged(text: &str, managed: &[String]) -> Vec<String> {
    domains(&rewrite(text, managed, &[]))
}
/// Xóa từ cuối: app thêm DOMAIN cuối file, không lấy mất dòng có sẵn trùng tên.
pub fn rewrite(text: &str, old: &[String], new: &[String]) -> String {
    let mut remaining: BTreeMap<&str, usize> = BTreeMap::new();
    for h in old {
        *remaining.entry(h.as_str()).or_default() += 1;
    }
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
    for (i, tokens) in domain_lines(text).into_iter().rev() {
        let mut kept = Vec::new();
        let mut changed = false;
        for (start, end, value) in tokens.iter().skip(2).rev() {
            let mut words: Vec<_> = value.split_whitespace().collect();
            words.retain(|h| {
                let key = h.to_ascii_lowercase();
                if let Some(n) = remaining
                    .get_mut(key.trim_end_matches('.'))
                    .filter(|n| **n > 0)
                {
                    *n -= 1;
                    changed = true;
                    false
                } else {
                    true
                }
            });
            kept.push((*start, *end, words.join(" ")));
        }
        if changed {
            if kept.iter().all(|(_, _, v)| v.is_empty()) {
                lines[i].clear();
            } else {
                for (start, end, value) in kept {
                    let replacement = if value.contains(' ') {
                        format!("\"{value}\"")
                    } else {
                        value
                    };
                    lines[i].replace_range(start..end, &replacement);
                }
            }
        }
    }
    let mut output = lines.concat();
    if !new.is_empty() && !output.is_empty() && !output.ends_with('\n') {
        output.push('\n');
    }
    for host in new {
        output.push_str("dhcp-option DOMAIN ");
        output.push_str(host);
        output.push('\n');
    }
    output
}

/// Dạng semantic của Fetch, bỏ comment; giữ nội dung inline block nguyên vẹn.
pub fn config_tokens(text: &str) -> Vec<Vec<String>> {
    let mut block: Option<String> = None;
    text.lines()
        .filter_map(|line| {
            let trim = line.trim();
            if let Some(tag) = &block {
                let value = vec![trim.to_owned()];
                if trim == format!("</{tag}>") {
                    block = None;
                }
                return Some(value);
            }
            if trim.starts_with('<') && trim.ends_with('>') {
                block = Some(trim[1..trim.len() - 1].into());
                return Some(vec![trim.into()]);
            }
            let fields: Vec<_> = tokens(line)
                .into_iter()
                .map(|(_, _, value)| value)
                .collect();
            (!fields.is_empty()).then_some(fields)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalization_and_rejection_table() {
        for (input, output) in [
            (
                "HTTPS://a:b@CAMERA.Example.VN:443/a?q=1#x",
                "camera.example.vn",
            ),
            ("*.Example.com.", "example.com"),
            ("https://bücher.de/a", "xn--bcher-kva.de"),
        ] {
            assert_eq!(normalize(input), Ok(output.into()), "{input}");
        }
        for input in [
            "10.20.30.40",
            "127.1",
            "0x7f000001",
            "[::1]",
            "http://[::1]:80/a",
            "localhost",
            "printer",
            "a.local",
            "com.vn",
            "co.uk",
            "github.io",
            "vercel.app",
            "web.app",
            "a_b.com",
            "-a.com",
            "a-.com",
            "a..com",
            "a.com\nremote",
            "a.com\\nremote",
            "%61.com",
            "foo.com:bad",
        ] {
            assert!(normalize(input).is_err(), "{input}");
        }
        assert!(normalize(&format!("{}.com", "a".repeat(64))).is_err());
        assert!(normalize(&format!(
            "{}.{}.{}.{}.com",
            "a".repeat(63),
            "a".repeat(63),
            "a".repeat(63),
            "a".repeat(63)
        ))
        .is_err());
        assert_eq!(unicode("xn--bcher-kva.de"), "bücher.de");
    }
    #[test]
    fn paste_injection_duplicates_limit_and_overlap() {
        let list = evaluate(&[],&[],"a.example.com,https://A.example.com/path;10.0.0.1\nremote evil.example.com\tdhcp-option DOMAIN bad.local",None,&[("Other <vpn>".into(),vec!["example.com".into()])]);
        assert_eq!(list.duplicates, 1);
        assert!(list.rows.iter().any(|r| r.error.is_some()));
        assert_eq!(list.rows[0].overlaps, vec!["Other <vpn>"]);
        assert!(validated(
            &list
                .rows
                .iter()
                .map(|r| r.ascii.clone())
                .collect::<Vec<_>>()
        )
        .is_err());
        let many = (0..201)
            .map(|i| format!("a{i}.example.com"))
            .collect::<Vec<_>>();
        assert_eq!(validated(&many), Err(SiteError::Limit));
        assert!(overlap("example.com", "a.example.com"));
        assert!(!overlap("badexample.com", "example.com"));
    }
    #[test]
    fn preserves_existing_multi_domain_inline_and_search() {
        let text="remote vpn.example.com\ndhcp-option DOMAIN existing.example.com managed.example.com\ndhcp-option DOMAIN \"two.example.com three.example.com\"\ndhcp-option DOMAIN-SEARCH managed.example.com\n<ca>\ndhcp-option DOMAIN managed.example.com\n</ca>\n";
        let result = rewrite(
            text,
            &["managed.example.com".into()],
            &["new.example.com".into()],
        );
        assert!(result.contains("DOMAIN existing.example.com "));
        assert!(result.contains("DOMAIN-SEARCH managed.example.com"));
        assert!(result.contains("<ca>\ndhcp-option DOMAIN managed.example.com\n</ca>"));
        assert!(result.contains("DOMAIN \"two.example.com three.example.com\""));
        assert_eq!(
            domains(&result),
            [
                "existing.example.com",
                "two.example.com",
                "three.example.com",
                "new.example.com"
            ]
        );
        assert_eq!(rewrite(text, &[], &[]), text);
        let dup = "dhcp-option DOMAIN x.example.com\ndhcp-option DOMAIN x.example.com\n";
        assert_eq!(
            rewrite(dup, &["x.example.com".into()], &[]),
            "dhcp-option DOMAIN x.example.com\n"
        );
        assert!(crate::ovpn_meta::parse(result.as_bytes()).is_ok());
    }
    #[test]
    fn merge_is_explicit_and_never_public_suffix() {
        let sites = vec!["a.com.vn".into(), "b.com.vn".into(), "c.com.vn".into()];
        assert!(merge_hints(&sites).is_empty());
        let sites = vec![
            "a.example.com.vn".into(),
            "b.example.com.vn".into(),
            "c.example.com.vn".into(),
        ];
        let before = evaluate(&sites, &[], "", None, &[]);
        assert_eq!(before.rows.len(), 3);
        assert_eq!(before.merges[0].parent, "example.com.vn");
        assert_eq!(evaluate(&sites, &[], "", Some("com.vn"), &[]).rows.len(), 3);
        assert_eq!(
            evaluate(&sites, &[], "", Some("example.com.vn"), &[]).rows[0].ascii,
            "example.com.vn"
        );
    }
}

#[cfg(test)]
mod boundary_tests {
    use super::*;
    #[test]
    fn merge_keeps_broader_parent_and_unrelated_rows() {
        let managed = [
            "example.com",
            "a.team.example.com",
            "b.team.example.com",
            "c.team.example.com",
            "other.example.net",
        ]
        .map(String::from);
        let result = evaluate(
            &managed,
            &["fixed.example.com".into()],
            "",
            Some("team.example.com"),
            &[],
        );
        assert_eq!(
            result
                .rows
                .iter()
                .map(|r| r.ascii.as_str())
                .collect::<Vec<_>>(),
            [
                "fixed.example.com",
                "example.com",
                "other.example.net",
                "team.example.com"
            ]
        );
        assert!(result.rows[0].existing);
    }
    #[test]
    fn overlap_equal_parent_child_and_label_boundaries() {
        let others = vec![
            ("Equal".into(), vec!["x.example.com".into()]),
            ("Parent".into(), vec!["example.com".into()]),
            ("Child".into(), vec!["a.x.example.com".into()]),
            ("Different".into(), vec!["badx.example.com".into()]),
        ];
        let result = evaluate(&[], &[], "x.example.com", None, &others);
        assert_eq!(result.rows[0].overlaps, ["Equal", "Parent", "Child"]);
        assert!(result.rows[0].error.is_none());
    }
    #[test]
    fn quoted_multi_domain_removal_keeps_unmanaged_tokens_and_inline_bytes() {
        let text = "dhcp-option DOMAIN \"fixed.example.com managed.example.com\" # keep\r\n<key>\r\n  secret # data\r\n</key>\r\n";
        let result = rewrite(text, &["managed.example.com".into()], &[]);
        assert!(result.starts_with("dhcp-option DOMAIN fixed.example.com # keep\r\n"));
        assert!(result.ends_with("<key>\r\n  secret # data\r\n</key>\r\n"));
    }
}
