/// Chỉ giữ mã lỗi; tuyệt đối không giữ nội dung phản hồi D-Bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DbusError {
    #[error("Không có quyền truy cập")]
    Denied,
    #[error("Không tìm thấy đối tượng")]
    NotFound,
    #[error("Dịch vụ chưa sẵn sàng")]
    Unavailable,
    #[error("Dữ liệu không hợp lệ")]
    InvalidInput,
    #[error("Tên cấu hình đã tồn tại")]
    DuplicateConfigName,
    #[error("Chưa cung cấp đủ thông tin xác thực")]
    ReadyMissingCredentials,
    #[error("Yêu cầu xác thực đã bị thu hồi")]
    HandleRevoked,
    #[error("Không xác định được kết quả thao tác")]
    Unknown,
}
impl From<zbus::Error> for DbusError {
    fn from(error: zbus::Error) -> Self {
        if let zbus::Error::MethodError(name, _, _) = &error {
            return match name.as_str() {
                "org.freedesktop.DBus.Error.AccessDenied" | "net.openvpn.v3.error.acl.denied" => {
                    Self::Denied
                }
                "org.freedesktop.DBus.Error.UnknownObject"
                | "org.freedesktop.DBus.Error.UnknownMethod" => Self::NotFound,
                "org.freedesktop.DBus.Error.ServiceUnknown"
                | "org.freedesktop.DBus.Error.NameHasNoOwner" => Self::Unavailable,
                "org.freedesktop.DBus.Error.InvalidArgs" => Self::InvalidInput,
                "net.openvpn.v3.error.ready" => Self::ReadyMissingCredentials,
                _ => Self::Unknown,
            };
        }
        if let zbus::Error::FDO(e) = error {
            return match *e {
                zbus::fdo::Error::AccessDenied(_) | zbus::fdo::Error::AuthFailed(_) => Self::Denied,
                zbus::fdo::Error::UnknownObject(_) | zbus::fdo::Error::UnknownMethod(_) => {
                    Self::NotFound
                }
                zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_) => {
                    Self::Unavailable
                }
                zbus::fdo::Error::InvalidArgs(_) => Self::InvalidInput,
                _ => Self::Unknown,
            };
        }
        Self::Unknown
    }
}
pub type Result<T> = std::result::Result<T, DbusError>;
pub(crate) fn cold_start(error: &zbus::Error) -> bool {
    if let zbus::Error::FDO(e) = error {
        return matches!(
            **e,
            zbus::fdo::Error::UnknownMethod(_)
                | zbus::fdo::Error::UnknownObject(_)
                | zbus::fdo::Error::ServiceUnknown(_)
        );
    }
    matches!(error, zbus::Error::MethodError(name, _, _) if matches!(name.as_str(),
        "org.freedesktop.DBus.Error.UnknownMethod" | "org.freedesktop.DBus.Error.UnknownObject" | "org.freedesktop.DBus.Error.ServiceUnknown"))
}
