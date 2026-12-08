"""Kiểm tra phân loại lỗi và quyền cho phép hạ bảo mật, không gọi D-Bus."""

import importlib
import sys
import types
import unittest
from unittest.mock import Mock, patch


try:
    import dbus
except ModuleNotFoundError as exc:
    if exc.name != "dbus":
        raise
    dbus = types.ModuleType("dbus")
    dbus.mainloop = types.ModuleType("dbus.mainloop")
    dbus.mainloop.glib = types.ModuleType("dbus.mainloop.glib")
    dbus.mainloop.glib.DBusGMainLoop = Mock()
    dbus.SystemBus = Mock(side_effect=AssertionError("Không được gọi D-Bus"))
    sys.modules.update({
        "dbus": dbus,
        "dbus.mainloop": dbus.mainloop,
        "dbus.mainloop.glib": dbus.mainloop.glib,
    })

# Runner CI không cần cài VPN client để kiểm tra logic thuần Python.
try:
    import openvpn3
except ModuleNotFoundError as exc:
    if exc.name != "openvpn3":
        raise
    openvpn3 = types.ModuleType("openvpn3")
    for name in (
        "ConfigurationManager", "Configuration", "SessionManager", "Session",
        "StatusMajor", "StatusMinor", "ClientAttentionType", "ClientAttentionGroup",
    ):
        setattr(openvpn3, name, Mock(name=name))
    sys.modules["openvpn3"] = openvpn3

wrapper = importlib.import_module("openvpn_wrapper")


RULE_CASES = (
    ("Compression error: compression not allowed", "allow-compression", "asym", False),
    ("Cipher algorithm not supported", "enable-legacy-algorithms", "true", True),
    ("Certificate signature uses SHA1", "tls-cert-profile", "legacy", True),
    ("TLS version too low", "tls-version-min", "tls_1_0", True),
)


class CompatTests(unittest.TestCase):
    def setUp(self):
        self.get_overrides = self.enterContext(patch.object(
            wrapper.OpenVPN3Wrapper, "get_config_overrides", return_value={}
        ))
        self.set_override = self.enterContext(patch.object(
            wrapper.OpenVPN3Wrapper, "set_config_override", return_value=(True, "")
        ))
        self.enterContext(patch.object(
            dbus, "SystemBus", side_effect=AssertionError("Không được gọi D-Bus")
        ))

    def worker(self, line, **kwargs):
        callback = Mock()
        worker = wrapper.VPNConnectWorker(
            7, "test-profile", "test-user", "test-password",
            compat_callback=callback, **kwargs
        )
        worker.last_error_line = line
        return worker, callback

    def assert_callback(self, callback, weakens):
        callback.assert_called_once()
        token, notes, actual_weakens = callback.call_args.args
        self.assertEqual(token, 7)
        self.assertTrue(notes)
        self.assertIs(actual_weakens, weakens)

    def test_classifies_all_four_rules_without_asserting_labels(self):
        self.assertEqual(len(wrapper.REACTIVE_COMPAT_RULES), 4)
        self.assertTrue(all(len(rule) == 5 for rule in wrapper.REACTIVE_COMPAT_RULES))
        for line, key, value, weakens in RULE_CASES:
            with self.subTest(key=key):
                result = wrapper.classify_compat_error(line)
                self.assertIsNotNone(result)
                actual_key, actual_value, _label, actual_weakens = result
                self.assertEqual((actual_key, actual_value), (key, value))
                self.assertIs(actual_weakens, weakens)

    def test_unrelated_or_empty_lines_have_no_rule(self):
        for line in (None, "", "AUTH_FAILED", "Connection timed out", "TLS handshake failed"):
            with self.subTest(line=line):
                self.assertIsNone(wrapper.classify_compat_error(line))

    def test_compression_error_detection(self):
        for line in ("COMPRESSION ERROR", "Compression not allowed"):
            with self.subTest(line=line):
                self.assertTrue(wrapper.is_compression_error(line))
        for line in (None, "", "Compression enabled", "AUTH_FAILED"):
            with self.subTest(line=line):
                self.assertFalse(wrapper.is_compression_error(line))

    def test_weakening_rules_require_explicit_permission(self):
        for line, key, _value, weakens in RULE_CASES:
            if not weakens:
                continue
            with self.subTest(key=key):
                worker, callback = self.worker(line, allow_weaken=False)
                self.assertFalse(worker._decide_retry())
                self.set_override.assert_not_called()
                self.get_overrides.assert_not_called()
                self.assert_callback(callback, True)
                self.assertNotIn(key, worker.applied_fixes)

    def test_weakening_rules_apply_once_with_permission(self):
        for line, key, value, weakens in RULE_CASES:
            if not weakens:
                continue
            with self.subTest(key=key):
                self.set_override.reset_mock()
                worker, callback = self.worker(line, allow_weaken=True)
                self.assertTrue(worker._decide_retry())
                self.set_override.assert_called_once_with("test-profile", key, value)
                self.assertIn(key, worker.applied_fixes)
                self.assert_callback(callback, True)

    def test_compression_applies_without_weaken_permission_and_does_not_repeat(self):
        line, key, value, _weakens = RULE_CASES[0]
        worker, callback = self.worker(line, allow_weaken=False)
        self.assertTrue(worker._decide_retry())
        self.assertIn(key, worker.applied_fixes)
        self.assertFalse(worker._decide_retry())
        self.set_override.assert_called_once_with("test-profile", key, value)
        self.assert_callback(callback, False)

    def test_already_applied_keys_do_not_retry(self):
        for line, key, _value, _weakens in RULE_CASES:
            with self.subTest(key=key):
                worker, callback = self.worker(line, allow_weaken=True)
                worker.applied_fixes.add(key)
                self.assertFalse(worker._decide_retry())
                self.set_override.assert_not_called()
                callback.assert_not_called()

    def test_auto_compat_disabled_never_retries(self):
        for line, key, _value, _weakens in RULE_CASES:
            with self.subTest(key=key):
                worker, callback = self.worker(line, auto_compat=False, allow_weaken=True)
                self.assertFalse(worker._decide_retry())
                self.set_override.assert_not_called()
                self.get_overrides.assert_not_called()
                callback.assert_not_called()

    def test_unrelated_error_does_not_retry(self):
        worker, callback = self.worker("AUTH_FAILED", allow_weaken=True)
        self.assertFalse(worker._decide_retry())
        self.set_override.assert_not_called()
        callback.assert_not_called()

    def test_failed_override_does_not_retry(self):
        self.set_override.return_value = (False, "")
        worker, callback = self.worker(RULE_CASES[0][0])
        self.assertFalse(worker._decide_retry())
        self.set_override.assert_called_once()
        callback.assert_not_called()


def _entry(name, connected=True, path=None):
    return {"config_name": name, "connected": connected,
            "path": path or f"/net/openvpn/v3/sessions/{name}"}


class PickExternalSessionTests(unittest.TestCase):
    pick = staticmethod(wrapper.OpenVPN3Wrapper.pick_external_session)

    def test_no_entries(self):
        self.assertIsNone(self.pick([], ["a"], "a"))

    def test_skips_not_connected(self):
        self.assertIsNone(self.pick([_entry("a", connected=False)], ["a"], "a"))

    def test_skips_unknown_profile(self):
        self.assertIsNone(self.pick([_entry("/tmp/x.ovpn")], ["a"], "a"))

    def test_prefers_selected_profile(self):
        entries = [_entry("a"), _entry("b")]
        self.assertEqual(self.pick(entries, ["a", "b"], "b")["config_name"], "b")

    def test_falls_back_to_first_known(self):
        entries = [_entry("x"), _entry("b"), _entry("a")]
        self.assertEqual(self.pick(entries, ["a", "b"], "c")["config_name"], "b")


if __name__ == "__main__":
    unittest.main()
