"""Kiểm tra hợp đồng dịch và các chuỗi trong mã ứng dụng."""

import ast
import json
import os
from pathlib import Path
import re
import string
import unittest
from unittest.mock import patch

import i18n

ROOT = Path(__file__).resolve().parents[1]
APP_MODULES = (
    'main.py', 'ui_widgets.py', 'openvpn_wrapper.py',
    'config_store.py', 'secret_store.py', 'i18n.py', 'textutil.py',
)


def docstring_nodes(tree):
    return {
        id(node.body[0].value)
        for node in ast.walk(tree)
        if isinstance(node, (ast.Module, ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef))
        and node.body and isinstance(node.body[0], ast.Expr)
        and isinstance(node.body[0].value, ast.Constant)
        and isinstance(node.body[0].value.value, str)
    }


def vietnamese_literals(source):
    tree = ast.parse(source)
    docs = docstring_nodes(tree)
    return [node.lineno for node in ast.walk(tree)
            if isinstance(node, ast.Constant) and isinstance(node.value, str)
            and id(node) not in docs and re.search('[À-ỹ]', node.value)]


class I18nTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.translations = {
            code: json.loads((ROOT / 'i18n' / f'{code}.json').read_text(encoding='utf-8'))
            for code in ('en', 'vi')
        }

    def setUp(self):
        language = i18n.get_language()
        self.addCleanup(i18n.set_language, language)

    def test_identical_flat_keys_and_placeholders(self):
        en, vi = (self.translations[code] for code in ('en', 'vi'))
        self.assertEqual(en.keys(), vi.keys())
        formatter = string.Formatter()
        for key in en:
            with self.subTest(key=key):
                self.assertIsInstance(en[key], str)
                self.assertIsInstance(vi[key], str)
                self.assertEqual(
                    [(name, spec, conv) for _, name, spec, conv in formatter.parse(en[key]) if name is not None],
                    [(name, spec, conv) for _, name, spec, conv in formatter.parse(vi[key]) if name is not None],
                )

    def test_every_literal_translation_key_exists(self):
        for path in ROOT.glob('*.py'):
            for node in ast.walk(ast.parse(path.read_text(encoding='utf-8'))):
                if (isinstance(node, ast.Call) and isinstance(node.func, ast.Name)
                        and node.func.id == 'tr' and node.args
                        and isinstance(node.args[0], ast.Constant)):
                    with self.subTest(file=path.name, line=node.lineno):
                        self.assertIn(node.args[0].value, self.translations['en'])
                        # Các tham số truyền vào phải đủ cho str.format.
                        fields = {name for _, name, _, _ in string.Formatter().parse(
                            self.translations['en'][node.args[0].value]) if name is not None}
                        self.assertTrue(fields.issubset({kw.arg for kw in node.keywords}))

    def test_app_modules_have_no_vietnamese_literals(self):
        # qt_compat.py nằm ngoài phạm vi được sửa của T-001.
        for name in APP_MODULES:
            with self.subTest(file=name):
                self.assertEqual(vietnamese_literals((ROOT / name).read_text(encoding='utf-8')), [])

    def test_literal_scanner_detects_strings_but_ignores_docstrings(self):
        self.assertEqual(vietnamese_literals('"""Tiếng Việt"""\n# tiếng Việt\nx = "Tiếng Việt"'), [3])
        self.assertEqual(vietnamese_literals('def f():\n    """Tiếng Việt"""\n    return f"Tiếng {1}"'), [3])

    def test_formatting_language_selection_and_unknown_key(self):
        self.assertEqual(i18n.available_languages(), {'en': 'English', 'vi': 'Tiếng Việt'})
        for code in ('en', 'vi'):
            i18n.set_language(code)
            self.assertEqual(i18n.get_language(), code)
            self.assertEqual(i18n.tr('traffic.age', p0=7), self.translations[code]['traffic.age'].format(p0=7))
            self.assertEqual(i18n.tr('missing.{key}', key_value=1), 'missing.{key}')
        i18n.set_language('unknown')
        self.assertEqual(i18n.get_language(), 'en')

    def test_missing_active_key_falls_back_to_english(self):
        i18n.set_language('vi')
        vietnamese = dict(i18n._TRANSLATIONS['vi'])
        vietnamese.pop('traffic.age')
        with patch.dict(i18n._TRANSLATIONS, {'vi': vietnamese}):
            self.assertEqual(i18n.tr('traffic.age', p0=3), '~ 3 seconds ago')

    def test_environment_precedence_and_default(self):
        for env, expected in (
            ({}, 'en'), ({'LANG': 'vi_VN.UTF-8'}, 'vi'),
            ({'LANGUAGE': 'vi:en', 'LC_ALL': 'en_US.UTF-8'}, 'vi'),
            ({'LANGUAGE': '', 'LC_ALL': 'en_US', 'LANG': 'vi_VN'}, 'en'),
            ({'LC_MESSAGES': 'vi_VN', 'LANG': 'en_US'}, 'vi'),
            ({'LANGUAGE': 'fr', 'LANG': 'vi'}, 'en'),
        ):
            with self.subTest(env=env), patch.dict(os.environ, env, clear=True):
                self.assertEqual(i18n._environment_language(), expected)

    def test_deferred_translation_keys_exist(self):
        # OPTIONS và REACTIVE_COMPAT_RULES lưu key để dịch sau lúc chọn ngôn ngữ.
        for name, variable in (('ui_widgets.py', 'OPTIONS'), ('openvpn_wrapper.py', 'REACTIVE_COMPAT_RULES')):
            tree = ast.parse((ROOT / name).read_text(encoding='utf-8'))
            for node in ast.walk(tree):
                if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == variable for t in node.targets):
                    for value in ast.walk(node.value):
                        if isinstance(value, ast.Constant) and isinstance(value.value, str) and value.value.startswith(('compat.', 'compression.')):
                            self.assertIn(value.value, self.translations['en'])


if __name__ == '__main__':
    unittest.main()
