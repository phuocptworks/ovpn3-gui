pub mod config_store;
pub mod dto;
pub mod fixture;
pub mod instance;
pub mod keyring;
pub mod lifecycle;
pub mod service;
pub mod startup_notice;
pub mod tray_state;
// Spike M0: phân tích CLI trước I/O và cô lập dữ liệu WebView.
use std::path::PathBuf;
/// Chiều rộng khóa cứng của cửa sổ chính.
pub const MAIN_WIDTH: f64 = 440.;
/// Dưới mức này màn đăng nhập có báo lỗi mất nút chính và Hero mất hai thẻ tốc độ.
pub const MAIN_MIN_HEIGHT: f64 = 520.;
/// Màn hình thấp (ví dụ 1080p ở scale 2) vẫn được thu tới mức này để không tràn.
pub const MAIN_FLOOR_HEIGHT: f64 = 460.;
/// Khoảng cao cho phép của cửa sổ chính theo chiều cao logic của màn hình.
pub fn main_height_bounds(monitor_height: f64) -> (f64, f64) {
    let max = (monitor_height - 80.).max(MAIN_FLOOR_HEIGHT);
    (MAIN_MIN_HEIGHT.min(max), max)
}
#[derive(Debug, Default, PartialEq)]
pub struct Options {
    pub fixture: Option<String>,
    pub data_root: Option<PathBuf>,
    pub readonly: bool,
    pub secret_backend: keyring::SecretBackend,
    pub hidden: bool,
    pub probe: bool,
    pub spike_check: bool,
    pub legacy_name: bool,
}
impl Options {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut out = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--fixture" => {
                    out.fixture = Some(
                        args.next()
                            .filter(|s| !s.starts_with('-'))
                            .ok_or("Thiếu fixture")?,
                    );
                }
                "--data-root" | "--dev-instance" => {
                    out.data_root = Some(
                        args.next()
                            .filter(|s| !s.starts_with('-'))
                            .ok_or("Thiếu thư mục")?
                            .into(),
                    );
                }
                "--secret-backend" => {
                    out.secret_backend = args.next().ok_or("Thiếu backend")?.parse()?
                }
                "--readonly" => out.readonly = true,
                "--hidden" | "--minimized" => out.hidden = true,
                "--probe" => out.probe = true,
                "--spike-check" => out.spike_check = true,
                "-name" => {
                    args.next().ok_or("Thiếu tên legacy")?;
                    out.legacy_name = true;
                }
                _ => return Err(format!("Cờ không hợp lệ: {arg}")),
            }
        }
        if out.fixture.is_some() {
            if out.probe || out.spike_check {
                return Err("Fixture không được kết hợp probe".into());
            }
            out.secret_backend = keyring::SecretBackend::Mock;
        }
        Ok(out)
    }
    pub fn skips_instance_lock(&self) -> bool {
        self.fixture.is_some() || self.probe || self.spike_check
    }
    pub fn guard_write(&self) -> Result<(), &'static str> {
        if self.readonly {
            Err("READONLY")
        } else {
            Ok(())
        }
    }
    pub fn webview_path(&self, fallback: &std::path::Path) -> PathBuf {
        self.data_root
            .as_deref()
            .unwrap_or(fallback)
            .join("webview")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn parse(a: &[&str]) -> Options {
        Options::parse(a.iter().map(|s| s.to_string())).unwrap()
    }
    #[test]
    fn aliases() {
        let o = parse(&[
            "--dev-instance",
            "/tmp/m0",
            "--minimized",
            "-name",
            "legacy",
        ]);
        assert!(o.hidden && o.legacy_name);
        assert_eq!(o.data_root, Some("/tmp/m0".into()));
    }
    #[test]
    fn isolation() {
        let o = parse(&["--readonly"]);
        assert_eq!(
            o.webview_path(std::path::Path::new("/tmp/ephemeral")),
            PathBuf::from("/tmp/ephemeral/webview")
        );
        let o = parse(&["--data-root", "/tmp/m0"]);
        assert_eq!(
            o.webview_path(std::path::Path::new("/unused")),
            PathBuf::from("/tmp/m0/webview")
        );
    }
    #[test]
    fn main_height_bounds_keep_primary_button_visible_and_fit_small_monitors() {
        assert_eq!(main_height_bounds(1080.), (520., 1000.));
        assert_eq!(main_height_bounds(768.), (520., 688.));
        assert_eq!(main_height_bounds(540.), (460., 460.));
        assert_eq!(main_height_bounds(400.), (460., 460.));
    }
    #[test]
    fn readonly() {
        assert!(parse(&["--readonly"]).guard_write().is_err());
        assert!(parse(&["--data-root", "/tmp/m0"]).guard_write().is_ok());
        assert!(Options::parse(Vec::new()).is_ok());
        assert!(Options::parse(vec!["--data-root".into()]).is_err());
    }
}
