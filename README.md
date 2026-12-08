# ovpn3 GUI

[Tiếng Việt](README.vi.md)

<img src="assets/app-icon/openvpn3-gui-128.png" width="64" alt="ovpn3 GUI icon">

A small Linux desktop client for **openvpn3-client**, built with Qt 6. Import
`.ovpn` profiles, connect with username/password or certificates, answer OTP
challenges, view live traffic, and keep the VPN in the system tray. The app uses
the OpenVPN 3 D-Bus API for sessions and the CLI for some profile operations.
While idle, the app also attaches to a session started outside it, for
example with `openvpn3 session-start`, if that profile is in its list.

The interface supports English and Vietnamese. This project is **not affiliated
with OpenVPN Inc.** OpenVPN is a trademark of OpenVPN Inc.

### Requirements

- **System:** Ubuntu 24.04 LTS; a graphical desktop session. A system tray is useful for background operation.
- **VPN backend:** `openvpn3-client` from the OpenVPN package repository, configured for your Ubuntu release. Verify it with `openvpn3 version`.
- **Desktop libraries:** Python 3.12+, PyQt6 with Qt SVG, D-Bus, PyGObject, and a Secret Service keyring such as GNOME Keyring. The `.deb` declares these dependencies.

### Install a release

Install `openvpn3-client` using OpenVPN's Linux installation instructions first.
Download the `.deb` from [GitHub Releases](https://github.com/phuocptworks/ovpn3-gui/releases),
then install it from the download directory:

```bash
sudo apt install ./openvpn3-gui_1.1.0_all.deb
```

Open **ovpn3 GUI** from Activities, or run `openvpn3-gui`. The application runs
as your desktop user; do not launch it with sudo.

### Run from source

After configuring the OpenVPN repository, install the dependencies and clone:

```bash
sudo apt install openvpn3-client python3-pyqt6 python3-pyqt6.qtsvg \
  python3-dbus python3-gi python3-keyring python3-secretstorage \
  libxcb-cursor0 qt6-gtk-platformtheme gnome-keyring
git clone https://github.com/phuocptworks/ovpn3-gui.git
cd ovpn3-gui
OPENVPN3_GUI_QT_BINDING=pyqt6 python3 main.py
```

For a desktop launcher and the `openvpn3-gui` command:

```bash
./install_launcher.sh
```

Ensure `~/.local/bin` is in your `PATH`, including the desktop session's `PATH`,
before enabling start at login. Keep the source checkout in place after
installing its launcher. PySide6 is also supported; the `.deb` uses PyQt6.

### Usage

1. Click **+ Import**, drop an `.ovpn` file into the window, or press `Ctrl+I`.
2. Select a profile and enter credentials if required. Certificate-only profiles skip the password form; **Enter credentials** overrides that choice when needed.
3. Click **Connect**. If the server requests OTP or another challenge, complete the dialog.
4. Click **Disconnect** to stop the VPN. Enter in the password field only connects.

Close the window to keep the app in the tray. **Quit** stops the GUI; an established VPN session
continues under openvpn3-client. Opening the app again adopts an existing
session for the selected profile. A second launch raises the existing window.

Tray colors indicate connected (green), connecting (amber), disconnected (gray),
or error (red). The graph shows live rates and session totals. Use **Copy** or
menu ☰ → **Copy log** (`Ctrl+Shift+C`) to copy logs: all saved usernames and the
current input username are replaced with `***`, case-insensitively. The on-screen
log is unchanged. Raw openvpn3 messages retain their original language. Review
copied logs before sharing: this feature masks known usernames, not every
possible sensitive value.

Menu ☰ also reloads profiles (`Ctrl+R`), forgets saved credentials, deletes a
profile, and opens About. Deletion requires confirmation and a disconnected
profile; it also forgets credentials but keeps the original `.ovpn` file.
`Ctrl+L` collapses logs; `Ctrl+Q` quits.

### Language and start at login

Use ☰ → **Language / Ngôn ngữ** → **English** or **Tiếng Việt**, then restart
the app. Without a saved choice, the first nonempty variable among `LANGUAGE`,
`LC_ALL`, `LC_MESSAGES`, and `LANG` selects Vietnamese when it starts with `vi`;
otherwise English is used. Missing translations fall back to English.

Enable ☰ → **Start at login** to create
`$XDG_CONFIG_HOME/autostart/openvpn3-gui.desktop` (default:
`~/.config/autostart/openvpn3-gui.desktop`). Disable it to remove the entry.
It runs `openvpn3-gui --minimized`: the window stays hidden when a system tray
is available, and opens normally otherwise. You can use the same flag manually.
This starts the GUI; it does not automatically connect a VPN.

### Compatibility and security

**Automatically adapt profiles** is enabled by default. Before connecting,
profiles containing `comp-lzo` or `compress` can receive the override
`allow-compression=asym`, which permits receiving compressed server data without
compressing outgoing traffic. The compression dialog also offers `no` and `yes`;
use `yes` only when required by your server and after considering compression risks.

Legacy encryption, legacy certificates, and TLS 1.0 require explicit opt-in via
☰ → **Allow weaker security for compatibility** (off by default). The app logs
and displays the requested override instead of enabling it without permission.
Automatic retries are limited to two. Overrides persist in the OpenVPN profile;
disabling automatic adaptation does not remove existing overrides. A retry with
OTP requires a new code. Prefer updating the server's security configuration.

### Password and configuration storage

| Data | Location |
|---|---|
| Usernames, remembered profile, language, compatibility preferences | `$XDG_CONFIG_HOME/openvpn3-gui/config.json`, default `~/.config/openvpn3-gui/config.json`; mode 0600 |
| Passwords | System keyring, service `openvpn3-gui`, keyed by profile name |
| Imported VPN profiles and overrides | Managed by openvpn3-client |
| Start-at-login entry | `$XDG_CONFIG_HOME/autostart/openvpn3-gui.desktop` |

**Remember username and password** saves the password only when a keyring is
available; otherwise only the username is remembered. Old plaintext passwords
are migrated to the keyring when possible. If migration fails, legacy entries
are retained and a warning identifies affected profiles. Forget saved credentials
through the menu to remove an entry from the app configuration and keyring.

Removing the package retains configuration, keyring entries, and the per-user
autostart file. Disable start at login before uninstalling if you enabled it.

```bash
sudo apt remove openvpn3-gui
```

### Troubleshooting

| Symptom | Check or action |
|---|---|
| `Compression Error` after connecting | Inspect the log and automatic compatibility setting; confirm the server's compression requirements. Manual override: `openvpn3 config-manage --config PROFILE --allow-compression asym`. |
| A profile works with OpenVPN 2.x but is missing here | Import its `.ovpn` file into openvpn3; OpenVPN 2.x and OpenVPN 3 do not share imported profiles. |
| Qt cannot load the `xcb` plugin | Install or reinstall `libxcb-cursor0`. |
| File chooser looks inconsistent | Install `qt6-gtk-platformtheme` on GNOME. |
| Password is not remembered | Ensure GNOME Keyring or another Secret Service backend is running and unlocked; sign out and back in after installing it. |
| Profile list is empty | Run `openvpn3 configs-list` and `openvpn3 version`; inspect terminal output from `openvpn3-gui`. |
| App does not start at login | Check the autostart file, that `openvpn3-gui` is in the desktop session's `PATH`, and that autostart is supported by the desktop. |

Known limitation: sessions started elsewhere after this GUI has opened are not
automatically discovered. Reopen the app to adopt the selected profile's session.

### Maintainers

`APP_VERSION` in `main.py` is the version source. Build with:

```bash
./packaging/build-deb.sh
dpkg-deb -c dist/openvpn3-gui_1.1.0_all.deb
```

The package includes `i18n.py`, `textutil.py`, and both JSON translation catalogs.

| File | Responsibility |
|---|---|
| `main.py` | Window, tray, single-instance IPC, settings, autostart, signal bridge |
| `ui_widgets.py` | Widgets and themed dialogs |
| `openvpn_wrapper.py` | D-Bus sessions, worker threads, profile operations and compatibility |
| `config_store.py`, `secret_store.py` | JSON configuration and system keyring |
| `i18n.py`, `i18n/en.json`, `i18n/vi.json` | Flat dotted translation keys, `str.format` placeholders, English fallback |
| `textutil.py` | Qt-independent username masking |
| `qt_compat.py` | PySide6 / PyQt6 imports and Qt enums |

Add every user-facing message to both JSON catalogs. Resolve translations inside
widget construction or at display time, rather than in module-level constants.
The language is fixed for the running UI; selecting a language saves it for the
next launch. Do not translate raw openvpn3 logs or directive names.

```bash
python3 -P -m py_compile main.py ui_widgets.py openvpn_wrapper.py config_store.py secret_store.py i18n.py
PYTHONPATH="$PWD" python3 -P -m unittest discover -s tests -v
```

The explicit `PYTHONPATH` makes local modules importable with Python's safe-path
flag (`-P`). Tests validate catalog parity, placeholders, literal keys, Vietnamese
literals in the translated app modules, masking, configuration, and compatibility.
Use a temporary `XDG_CONFIG_HOME` for smoke tests to isolate user settings.

Maintenance pitfalls: `LD_LIBRARY_PATH` takes effect at process startup, so the
bundled-library fallback re-executes Python. Call `Ready()` after `ProvideInput()`
before `Connect()`. Keep D-Bus operations out of the UI thread, preserve OpenVPN
log-category ordering, and avoid connecting password Enter to a disconnect toggle.
The launcher passes `-name openvpn3-gui` for GNOME window/icon matching.

### License and credits

- **Application:** [MIT](LICENSE), Copyright (c) 2026 phuocptworks.
- **Inter fonts:** SIL Open Font License 1.1; see `assets/fonts/Inter-LICENSE.txt`.
- **Feather icons:** MIT; used for menu, help, eye, cloud, download and upload icons.
- **App icon:** Custom artwork for ovpn3 GUI.

This independent project is not affiliated with OpenVPN Inc.
