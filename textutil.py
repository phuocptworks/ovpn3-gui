"""Pure text helpers used when exporting application logs."""

import re


def mask_usernames(text, usernames) -> str:
    names = {name for name in usernames if isinstance(name, str) and name.strip()}
    if not names:
        return text
    pattern = "|".join(re.escape(name) for name in sorted(names, key=lambda name: (-len(name), name)))
    return re.sub(pattern, "***", text, flags=re.IGNORECASE)
