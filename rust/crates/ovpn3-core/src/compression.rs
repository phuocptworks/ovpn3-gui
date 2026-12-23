//! Phân loại chỉ thị nén độc lập với giới hạn và lỗi metadata.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct CompressionDirectives {
    pub legacy: bool,
    pub forbidden: bool,
}
pub fn scan(text: &str) -> CompressionDirectives {
    let mut result = CompressionDirectives::default();
    let mut block: Option<String> = None;
    for line in text.lines() {
        let line = line
            .split(['#', ';'])
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if let Some(tag) = &block {
            if line == format!("</{tag}>") {
                block = None;
            }
            continue;
        }
        if line.starts_with('<') && line.ends_with('>') {
            if !line.starts_with("</") {
                block = Some(line[1..line.len() - 1].to_owned());
            }
            continue;
        }
        let mut words = line.split_whitespace();
        let directive = words.next().unwrap_or("").trim_start_matches("--");
        let argument = words.next().map(|s| s.trim_matches(['"', '\'']));
        match directive {
            "comp-lzo" => result.legacy = true,
            "compress" if argument != Some("stub-v2") => result.legacy = true,
            "allow-compression" if argument == Some("no") => result.forbidden = true,
            _ => {}
        }
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_text_independent_scan() {
        assert!(scan("--CoMp-LzO no # comment").legacy);
        assert!(!scan("# compress\n; comp-lzo\n<ca>\ncompress\n</ca>\ncompress stub-v2").legacy);
        assert!(scan("compress lz4\n--ALLOW-COMPRESSION NO ; c").forbidden);
        let text = format!("{}\ncompress lz4", "#padding\n".repeat(40000));
        assert!(crate::ovpn_meta::parse(text.as_bytes()).is_ok());
        let rejected = "port invalid\ncomp-lzo";
        assert!(crate::ovpn_meta::parse(rejected.as_bytes()).is_err());
        assert!(scan(rejected).legacy);
        assert!(scan(&text).legacy);
        assert!(scan("<ca>\nignored\n</ca>\ncompress").legacy);
    }
}
