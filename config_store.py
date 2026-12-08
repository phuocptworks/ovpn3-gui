"""
Lưu cấu hình người dùng của openvpn3-gui.

Thay đổi so với bản cũ:
  - Mật khẩu KHÔNG còn nằm trong config.json, chuyển sang keyring hệ thống.
  - Tự động migrate mật khẩu plaintext còn sót lại từ bản cũ sang keyring,
    rồi xoá khỏi file JSON.
  - File config được chmod 0600.
"""

from i18n import tr

import json
import os
import stat

from secret_store import SecretStore

CONFIG_DIR = os.path.join(os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config"), "openvpn3-gui")
CONFIG_FILE = os.path.join(CONFIG_DIR, "config.json")

DEFAULT_DATA = {
    "last_selected_profile": "",
    "profiles": {},
}


class ConfigStore:
    def __init__(self):
        os.makedirs(CONFIG_DIR, mode=0o700, exist_ok=True)
        self.secrets = SecretStore()

        # Kết quả migrate, main.py đọc để hiện thông báo lên UI
        self.migrated_profiles = []
        self.plaintext_left = []

        self.data = self._load()
        self._migrate_plaintext_passwords()

    # --- Đọc / ghi file -------------------------------------------------------

    def _load(self):
        if not os.path.exists(CONFIG_FILE):
            return dict(DEFAULT_DATA, profiles={})

        try:
            with open(CONFIG_FILE, "r", encoding="utf-8") as fh:
                data = json.load(fh)
        except Exception as exc:
            print(tr('config.read_failed', p0=exc))
            return dict(DEFAULT_DATA, profiles={})

        if not isinstance(data, dict):
            return dict(DEFAULT_DATA, profiles={})

        data.setdefault("last_selected_profile", "")
        if not isinstance(data.get("profiles"), dict):
            data["profiles"] = {}
        return data

    def save(self):
        try:
            tmp_path = CONFIG_FILE + ".tmp"
            with open(tmp_path, "w", encoding="utf-8") as fh:
                json.dump(self.data, fh, indent=2, ensure_ascii=False)
            os.chmod(tmp_path, stat.S_IRUSR | stat.S_IWUSR)  # 0600
            os.replace(tmp_path, CONFIG_FILE)
        except Exception as exc:
            print(tr('config.write_failed', p0=exc))

    # --- Migrate mật khẩu plaintext của bản cũ --------------------------------

    def _migrate_plaintext_passwords(self):
        changed = False

        for name, prof in self.data.get("profiles", {}).items():
            if not isinstance(prof, dict):
                continue

            legacy_pw = prof.get("password", "")
            if not legacy_pw:
                # Không có gì để migrate, chỉ dọn key rỗng
                if "password" in prof:
                    prof.pop("password", None)
                    changed = True
                continue

            if self.secrets.available and self.secrets.set_password(name, legacy_pw):
                prof.pop("password", None)
                self.migrated_profiles.append(name)
                changed = True
            else:
                # Không có keyring: giữ lại để không làm mất mật khẩu của user,
                # nhưng ghi nhận để UI cảnh báo.
                self.plaintext_left.append(name)

        if changed:
            self.save()

        # Siết quyền file kể cả khi không migrate gì
        try:
            if os.path.exists(CONFIG_FILE):
                os.chmod(CONFIG_FILE, stat.S_IRUSR | stat.S_IWUSR)
        except Exception:
            pass

    # --- Profile được chọn lần cuối ------------------------------------------

    def get_last_profile(self):
        return self.data.get("last_selected_profile", "")

    def set_last_profile(self, profile_name):
        if self.data.get("last_selected_profile") == profile_name:
            return
        self.data["last_selected_profile"] = profile_name
        self.save()

    # --- Thông tin đăng nhập --------------------------------------------------

    def get_profile_credentials(self, profile_name):
        prof = self.data.get("profiles", {}).get(profile_name, {})
        if not isinstance(prof, dict):
            prof = {}

        remember = bool(prof.get("remember", True))

        password = ""
        if remember:
            if self.secrets.available:
                password = self.secrets.get_password(profile_name)

        return {
            "username": prof.get("username", ""),
            "password": password,
            "remember": remember,
        }

    def set_profile_credentials(self, profile_name, username, password, remember=True):
        if not profile_name:
            return

        profiles = self.data.setdefault("profiles", {})
        entry = {"username": username if remember else "", "remember": bool(remember)}

        if remember:
            # Không có keyring thì không lưu mật khẩu, chỉ nhớ username
            if self.secrets.available:
                self.secrets.set_password(profile_name, password)
        else:
            if self.secrets.available:
                self.secrets.delete_password(profile_name)

        profiles[profile_name] = entry
        self.save()

    # --- Thiết lập chung của app ---------------------------------------------

    def get_setting(self, key, default=None):
        settings = self.data.get("settings")
        if not isinstance(settings, dict):
            return default
        return settings.get(key, default)

    def set_setting(self, key, value):
        settings = self.data.get("settings")
        if not isinstance(settings, dict):
            settings = {}
            self.data["settings"] = settings
        if settings.get(key) == value:
            return
        settings[key] = value
        self.save()

    def forget_profile(self, profile_name):
        """Xoá sạch thông tin đăng nhập của một profile."""
        self.data.get("profiles", {}).pop(profile_name, None)
        if self.secrets.available:
            self.secrets.delete_password(profile_name)
        self.save()

    # --- Trạng thái keyring cho UI -------------------------------------------

    def secret_backend_status(self):
        if self.secrets.available:
            return True, self.secrets.backend_name
        return False, self.secrets.error
