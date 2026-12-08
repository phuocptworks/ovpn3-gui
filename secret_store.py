"""
Lưu mật khẩu VPN vào keyring hệ thống (gnome-keyring / KDE Wallet qua
Secret Service D-Bus API) thay vì ghi plaintext ra file JSON.

Bản cũ lưu mật khẩu dạng chữ thường trong ~/.config/openvpn3-gui/config.json
với quyền file mặc định, bất kỳ process nào chạy dưới cùng user đều đọc được.

Nếu không có keyring backend khả dụng, module báo available = False và
config_store sẽ giữ nguyên cách cũ nhưng hiện cảnh báo lên UI, chứ không
âm thầm làm mất mật khẩu của người dùng.
"""

KEYRING_SERVICE = "openvpn3-gui"

# Tên backend cho biết keyring không dùng được
_DEAD_BACKENDS = ("fail", "null")


class SecretStore:
    def __init__(self):
        self._keyring = None
        self.backend_name = ""
        self.error = ""

        try:
            import keyring
        except ImportError:
            self.error = (
                "Chưa cài thư viện keyring. "
                "Chạy: pip install --user keyring"
            )
            return
        except Exception as exc:
            self.error = f"Lỗi import keyring: {exc}"
            return

        try:
            backend = keyring.get_keyring()
            self.backend_name = backend.__class__.__name__
        except Exception as exc:
            self.error = f"Không lấy được keyring backend: {exc}"
            return

        lowered = self.backend_name.lower()
        if any(dead in lowered for dead in _DEAD_BACKENDS):
            self.error = (
                f"Không có keyring backend khả dụng ({self.backend_name}). "
                "Cần gnome-keyring hoặc kwallet đang chạy."
            )
            return

        self._keyring = keyring

    @property
    def available(self):
        return self._keyring is not None

    def get_password(self, profile_name):
        if not self._keyring or not profile_name:
            return ""
        try:
            return self._keyring.get_password(KEYRING_SERVICE, profile_name) or ""
        except Exception as exc:
            self.error = f"Đọc keyring thất bại: {exc}"
            return ""

    def set_password(self, profile_name, password):
        if not self._keyring or not profile_name:
            return False
        try:
            if password:
                self._keyring.set_password(KEYRING_SERVICE, profile_name, password)
            else:
                self.delete_password(profile_name)
            return True
        except Exception as exc:
            self.error = f"Ghi keyring thất bại: {exc}"
            return False

    def delete_password(self, profile_name):
        if not self._keyring or not profile_name:
            return False
        try:
            self._keyring.delete_password(KEYRING_SERVICE, profile_name)
            return True
        except Exception:
            # Không tồn tại thì coi như đã xoá xong
            return True
