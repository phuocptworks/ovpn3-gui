"""File-based English and Vietnamese translations, independent of Qt."""

import json
import os
from pathlib import Path

_TRANSLATIONS = {}
for _code in ("en", "vi"):
    with (Path(__file__).with_name("i18n") / f"{_code}.json").open(encoding="utf-8") as _file:
        _TRANSLATIONS[_code] = json.load(_file)


def _environment_language():
    for name in ("LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"):
        value = os.environ.get(name, "")
        if value:
            return "vi" if value.lower().startswith("vi") else "en"
    return "en"


_language = _environment_language()


def set_language(code):
    global _language
    _language = code if isinstance(code, str) and code in _TRANSLATIONS else "en"


def get_language():
    return _language


def available_languages():
    return {code: _TRANSLATIONS["en"][f"language.{code}"] for code in ("en", "vi")}


def tr(key, **kwargs) -> str:
    template = _TRANSLATIONS[_language].get(key, _TRANSLATIONS["en"].get(key))
    if template is None:
        return key
    return template.format(**kwargs)
