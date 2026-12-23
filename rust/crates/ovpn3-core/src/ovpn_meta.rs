pub const MAX_IMPORT_BYTES: usize = 1_048_576;
pub const MAX_META_SCAN_BYTES: usize = 262_144;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEndpoint {
    pub proto: String,
    pub host: String,
    pub port: u16,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OvpnMeta {
    pub remotes: Vec<RemoteEndpoint>,
    pub auth_user_pass: bool,
    pub static_challenge: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportError {
    #[error("Tệp vượt quá 1 MiB")]
    TooLarge,
    #[error("Tệp chứa byte NUL")]
    Nul,
    #[error("Tệp không phải UTF-8")]
    Encoding,
    #[error("Cấu hình không hợp lệ")]
    Invalid,
    #[error("Cấu hình tham chiếu tệp ngoài: {0:?}")]
    ExternalFileRefs(Vec<String>),
}
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportDraft {
    pub name: String,
    pub content: Option<String>,
    pub metadata: Option<OvpnMeta>,
}
impl ImportDraft {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
pub fn parse(bytes: &[u8]) -> Result<OvpnMeta, ImportError> {
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(ImportError::TooLarge);
    }
    if bytes.contains(&0) {
        return Err(ImportError::Nul);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::Encoding)?;
    let mut meta = OvpnMeta::default();
    let mut refs = vec![];
    let mut block: Option<String> = None;
    let mut proto = "udp".to_string();
    let mut port = 1194;
    let mut offset = 0;
    // Kiểm tra an toàn trên toàn bộ tệp; chỉ trích metadata trong 256 KiB đầu.
    for line in text.lines() {
        let start = offset;
        offset += line.len() + 1;
        let line = line.trim();
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        if let Some(tag) = &block {
            if line == format!("</{tag}>") {
                block = None
            }
            continue;
        }
        if line.starts_with('<') && line.ends_with('>') {
            let tag = &line[1..line.len() - 1];
            if tag.starts_with('/') {
                return Err(ImportError::Invalid);
            }
            block = Some(tag.into());
            continue;
        }
        let fields: Vec<_> = line.split_whitespace().collect();
        let directive = fields[0].trim_start_matches("--");
        let arg = fields
            .get(1)
            .map(|s| s.trim_matches(|c| c == '"' || c == char::from(39)));
        if matches!(
            directive,
            "ca" | "cert"
                | "key"
                | "tls-auth"
                | "tls-crypt"
                | "tls-crypt-v2"
                | "pkcs12"
                | "secret"
                | "auth-user-pass"
        ) && arg.is_some_and(|a| a != "[inline]" && !a.starts_with(['#', ';']))
            && !refs.contains(&directive.to_string())
        {
            refs.push(directive.into());
        }
        if start >= MAX_META_SCAN_BYTES {
            continue;
        }
        match directive {
            "proto" => proto = arg.ok_or(ImportError::Invalid)?.into(),
            "port" | "rport" => {
                port = arg
                    .ok_or(ImportError::Invalid)?
                    .parse()
                    .map_err(|_| ImportError::Invalid)?
            }
            "remote" => {
                let host = arg.ok_or(ImportError::Invalid)?.to_string();
                let remote_port = fields
                    .get(2)
                    .map(|s| s.parse::<u16>())
                    .transpose()
                    .map_err(|_| ImportError::Invalid)?
                    .unwrap_or(port);
                if remote_port == 0 {
                    return Err(ImportError::Invalid);
                }
                meta.remotes.push(RemoteEndpoint {
                    host,
                    port: remote_port,
                    proto: fields.get(3).unwrap_or(&proto.as_str()).to_string(),
                });
            }
            "auth-user-pass" => meta.auth_user_pass = true,
            "static-challenge" => meta.static_challenge = true,
            _ => {}
        }
    }
    if !refs.is_empty() {
        return Err(ImportError::ExternalFileRefs(refs));
    }
    if block.is_some() {
        return Err(ImportError::Invalid);
    }
    Ok(meta)
}
