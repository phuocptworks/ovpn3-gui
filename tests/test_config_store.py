"""Kiểm tra lưu credentials trong HOME tạm và keyring giả trong bộ nhớ."""

import importlib.util
import json
import os
from pathlib import Path
import stat
import tempfile
import unittest
from unittest.mock import patch

import secret_store


class InMemoryKeyring:
    def __init__(self):
        self.entries = {}
        self.deleted = []

    def get_password(self, service, username):
        return self.entries.get((service, username))

    def set_password(self, service, username, password):
        self.entries[service, username] = password

    def delete_password(self, service, username):
        self.deleted.append((service, username))
        self.entries.pop((service, username), None)


class ConfigStoreTests(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.dict(os.environ, {
            "HOME": str(self.home), "XDG_CONFIG_HOME": str(self.home / ".config"),
        }))
        self.keyring = None

        def init_secrets(store):
            store._keyring = self.keyring
            store.backend_name = "test"
            store.error = ""

        # Chặn constructor trước khi ConfigStore được tạo: không dò backend thật.
        self.enterContext(patch.object(secret_store.SecretStore, "__init__", init_secrets))
        spec = importlib.util.spec_from_file_location(
            "_isolated_config_store", Path(__file__).resolve().parents[1] / "config_store.py"
        )
        self.module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.module)
        self.config_file = Path(self.module.CONFIG_FILE)
        self.assertTrue(self.config_file.is_relative_to(self.home))

    def saved_data(self):
        with self.config_file.open(encoding="utf-8") as handle:
            return json.load(handle)

    def assert_no_plaintext(self):
        data = self.saved_data()
        for profile in data["profiles"].values():
            self.assertNotIn("password", profile)
        self.assertNotIn("test-secret-value", self.config_file.read_text(encoding="utf-8"))
        return data

    def test_unavailable_keyring_saves_username_but_never_password(self):
        store = self.module.ConfigStore()
        self.assertFalse(store.secrets.available)
        store.set_profile_credentials("vpn", "test-user", "test-secret-value", remember=True)
        data = self.assert_no_plaintext()
        self.assertEqual(data["profiles"]["vpn"]["username"], "test-user")
        reloaded = self.module.ConfigStore()
        self.assertEqual(reloaded.get_profile_credentials("vpn"), {
            "username": "test-user", "password": "", "remember": True,
        })

    def test_password_round_trips_through_keyring_only(self):
        self.keyring = InMemoryKeyring()
        store = self.module.ConfigStore()
        self.assertTrue(store.secrets.available)
        store.set_profile_credentials("vpn", "test-user", "test-secret-value", remember=True)
        self.assert_no_plaintext()
        self.assertEqual(self.keyring.entries, {
            (secret_store.KEYRING_SERVICE, "vpn"): "test-secret-value",
        })
        reloaded = self.module.ConfigStore()
        self.assertEqual(reloaded.get_profile_credentials("vpn"), {
            "username": "test-user", "password": "test-secret-value", "remember": True,
        })

    def test_remember_false_clears_username_and_deletes_password(self):
        self.keyring = InMemoryKeyring()
        store = self.module.ConfigStore()
        store.set_profile_credentials("vpn", "test-user", "test-secret-value", remember=True)
        store.set_profile_credentials("vpn", "test-user", "test-secret-value", remember=False)
        self.assert_no_plaintext()
        self.assertEqual(self.saved_data()["profiles"]["vpn"], {
            "username": "", "remember": False,
        })
        self.assertEqual(self.keyring.entries, {})
        self.assertEqual(self.keyring.deleted, [(secret_store.KEYRING_SERVICE, "vpn")])
        self.assertEqual(self.module.ConfigStore().get_profile_credentials("vpn"), {
            "username": "", "password": "", "remember": False,
        })

    def test_saved_file_mode_is_0600(self):
        store = self.module.ConfigStore()
        store.set_profile_credentials("vpn", "test-user", "test-secret-value")
        self.assertEqual(stat.S_IMODE(self.config_file.stat().st_mode), 0o600)
        self.config_file.chmod(0o644)
        store.set_setting("auto_compat", False)
        self.assertEqual(stat.S_IMODE(self.config_file.stat().st_mode), 0o600)
        self.assertIs(self.module.ConfigStore().get_setting("auto_compat"), False)


if __name__ == "__main__":
    unittest.main()
