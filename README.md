# ovpn3-gui

[Tiếng Việt](README.vi.md)

<img src="assets/app-icon/openvpn3-gui-128.png" width="64" alt="ovpn3-gui icon">

`ovpn3-gui` is an unofficial Linux desktop client for `openvpn3-client`, built with Rust and Tauri 2. It manages `.ovpn` profiles, multiple concurrent VPN connections, OTP challenges, system Keyring credentials, live traffic charts, and a system tray icon over the OpenVPN 3 D-Bus API.

<p>
  <img src="assets/screenshots/main-list-en.png" width="360" alt="Active VPN and profile list (synthetic data)">
  <img src="assets/screenshots/otp-prompt-en.png" width="360" alt="OTP verification dialog (synthetic data)">
</p>

## Requirements

- **Tested platform:** Ubuntu 24.04 LTS, GNOME on X11, `amd64`.
- **Untested:** Wayland sessions, non-GNOME desktops, other Linux distributions, and non-`amd64` architectures such as `arm64`.
- **VPN backend:** `openvpn3-client` from the OpenVPN Linux package repository. Check your setup with `openvpn3 version`.
- **Runtime packages:** The `.deb` package depends on `openvpn3-client`, `libayatana-appindicator3-1`, `xdg-desktop-portal`, GTK 3, and WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`). It recommends `xdg-desktop-portal-gnome` (or `xdg-desktop-portal-gtk`) and `gnome-keyring` (or another Secret Service keyring).

## Install

Install `openvpn3-client` first using OpenVPN's Linux installation instructions. Download `openvpn3-gui_<version>_amd64.deb` from [GitHub Releases](https://github.com/phuocptworks/ovpn3-gui/releases), then install it from the download directory:

```bash
sudo apt install ./openvpn3-gui_<version>_amd64.deb
```

Open **ovpn3-gui** from Activities, or run `openvpn3-gui` as your desktop user. Do not launch it with `sudo`.

## Upgrading from 1.x

Version 1.x keeps running in the tray after the upgrade. Quit it once, then open `ovpn3-gui` again. Quitting 1.x disconnects any VPN that 1.x itself started, so finish work that depends on that VPN first. From 2.0, **Quit** leaves connected VPN sessions running.

Existing `config.json` settings and system Keyring entries carry over. If an older 1.x config still holds a plaintext password, `ovpn3-gui` moves it to the Keyring and removes it from `config.json` the next time you connect that profile while the Keyring is unlocked.

## Usage

### First connection

1. Open **Manage profiles**, click **Add** (or press `Ctrl+I`), or drop an `.ovpn` file into the window.
2. Review the server and protocol preview, enter a display name, and confirm. Profiles that reference external files (separate `ca`, `cert`, `key`, or `tls-auth` files) cannot be imported over D-Bus; use an `.ovpn` file with inline blocks.
3. Click **Connect** next to the profile.
4. If the server asks for credentials, enter **Username** and **Password**. Check **Remember sign-in** if you want to store them in the Keyring.
5. Click **Disconnect** to stop the VPN.

### Multiple VPNs

When one VPN is active, the main view shows its 60-second traffic chart, live download and upload rates, session totals, uptime, server, and protocol. Click **Connect another VPN** to open the profile list and start another connection.

When two or more VPNs are active, the window switches to a list view with a compact sparkline and a separate **Disconnect** button for each VPN.

### Servers that use compression

OpenVPN 3 refuses compression by default, so a profile with `comp-lzo` or `compress` can sign in and then stop. When you press **Connect**, the app sets `allow-compression=asym` on such a profile before connecting and shows a notice once.

- **What it allows:** the server may send compressed data. The app never compresses what you send.
- **Remaining risk:** the size of compressed replies can leak information about traffic that is not encrypted inside the VPN, such as plain HTTP.
- **When it does nothing:** the profile already has an `allow-compression` setting, contains `allow-compression no`, is sealed, or belongs to another user.
- **A profile without either line:** the app cannot tell in advance that the server uses compression. If sign-in succeeds and the connection then fails, look for `Compression Error` in the [OpenVPN 3 log](#troubleshooting) and run `openvpn3 config-manage --config NAME --allow-compression asym`.
- **To forbid it:** run `openvpn3 config-manage --config NAME --allow-compression no`. Removing the setting with `--unset-override` is not enough, because the app sets it again on the next connection.

### OTP and browser sign-in

When a server asks for an OTP code, the **Verification code** dialog opens with 6 boxes. If your code is longer than 6 characters, click **Code is longer than 6** or paste the full code directly. Leading zeros are preserved.

When a server requires browser sign-in, `ovpn3-gui` accepts HTTPS links only and opens the link only when you click **Open sign-in page**.

### Saved passwords

Passwords are stored in the system Keyring under service `openvpn3-gui` and keyed by profile name. `ovpn3-gui` never writes passwords to `config.json`.

- **When passwords are saved:** Checking **Remember sign-in** during login saves the password to the Keyring only after the VPN reaches **Connected**.
- **Editing or forgetting:** Open **Manage profiles**, select a profile, and click **Edit** (or **Add**) next to **Credentials**. Leave the password field blank to keep the existing password and change only the username. Click **Forget** to remove both the saved username and password. After an OTP rejection, you can also click **Change saved password** inside the OTP dialog.
- **When auto-fill stops:**
  - Without OTP, one rejected sign-in stops auto-fill and opens the **Sign in** form with your username prefilled on the next attempt.
  - With OTP, auto-fill stops after two consecutive rejections before any successful connection.
  - Clicking **Forget**, or deleting a profile outside the app and importing a new one with the same name, disables automatic sign-in until you confirm or re-enter credentials.
  - Private key passphrases, proxy credentials, and PKCS#11 PINs are never auto-filled from the VPN password and are never saved to the Keyring.

### Tray, close, and quit

The tray icon is green when at least one VPN is connected and gray otherwise. Its menu lists **Open ovpn3-gui**, active sessions with their status, and **Quit**.

- **Close window:** When **Minimize to tray on close** is on and a tray is available, closing the window hides it to the tray. Otherwise, closing minimizes the window to the taskbar so it is never lost. Open password fields are cleared whenever the window hides.
- **Quit:** **Quit** (`Ctrl+Q`, app menu, or tray menu) closes the GUI and leaves connected VPN sessions running under `openvpn3-client`. Reopening `ovpn3-gui` adopts those sessions again. If a connection is still waiting for sign-in or OTP, **Quit** asks for confirmation and cancels only the pending attempt.
- **Single instance:** Launching `ovpn3-gui` while it is already running raises the existing window.

### Settings

Open the app menu and choose **Settings**. There are four options:

- **Theme:** **Follow system**, **Dark**, or **Light**. System theme is read through the desktop Settings Portal.
- **Language:** `Tiếng Việt` or `English`. The change applies immediately to both the main window and the **Logs** window.
- **Start at login:** Creates or removes `$XDG_CONFIG_HOME/autostart/openvpn3-gui.desktop`, which runs `/usr/bin/openvpn3-gui --minimized`. It starts the GUI hidden in the tray when available and does not connect any VPN automatically.
- **Minimize to tray on close:** On by default.

### Keyboard shortcuts

| Window | Shortcut | Action |
|---|---|---|
| Main | `Ctrl+I` | Add profile (import `.ovpn`) |
| Main | `Ctrl+R` | Refresh profiles and active sessions |
| Main | `Ctrl+Q` | Quit `ovpn3-gui` |
| Main | `Esc` | Go back from a subview or close a dialog |
| Main | `Tab` | Move focus across controls |
| Logs | `Ctrl+A` | Select all currently filtered entries |
| Logs | `Ctrl+C` | Copy selected entries |
| Logs | `Click`, `Ctrl+Click`, `Shift+Click` | Select one, multiple, or a range of entries |
| Logs | `Esc` | Close the context menu or dialog |

### Logs

Click **Logs** to open the separate log window. It records structured status events only (connected, ended, waiting for sign-in, reconnecting, access denied, unknown), up to 200 entries per session and 1,000 in memory. Raw OpenVPN logs, passwords, and OTP codes are never recorded.

**Hide sensitive details** is on by default. It replaces profile names with anonymous labels (`VPN 1`, `VPN 2`, ...) and masks usernames, email addresses, `tunN` devices, hostnames, and IPv4/IPv6 addresses with `[redacted]`. Click **Preview** to check the exact text that **Copy** puts on the clipboard.

## Troubleshooting

| Symptom | Cause and action |
|---|---|
| Desktop notice says "The old ovpn3-gui is still running" | Version 1.x is still running in the tray and holds the activation socket. Quit the 1.x window once, then open `ovpn3-gui` again. Quitting 1.x disconnects any VPN that 1.x started. |
| Second VPN stays on **Connecting...** and shows **Taking longer than usual** | After 15 seconds, the app warns that the connection is slow. If the active VPN uses the same server, the warning appears after 5 seconds and names that VPN. An already-connected VPN can change DNS or routes so the second VPN server cannot be reached. `ovpn3-gui` does not change DNS or routing; disconnect the other VPN first and try again. |
| **Connection failed** without a reason | OpenVPN 3 closes a failed session at once, so the app often cannot read why. Run `journalctl --since "10 min ago" \| grep openvpn3` and look at the last lines before `Stopping VPN client`. |
| **VPN was disconnected** | The VPN was on and then closed without you pressing **Disconnect** in the app. The server, the network or another tool such as `openvpn3 session-manage` can do this. Press **Connect** to start it again. |
| **Compression setting mismatch** | OpenVPN 3 stopped the connection because of a compression setting. Open the profile details to see whether the app can fix it, and read [Servers that use compression](#servers-that-use-compression). |
| **Wrong password or OTP** | OpenVPN 3 does not tell a wrong password apart from a wrong or expired OTP code. Wait for a fresh code and retry. If your password changed, click **Change saved password** in the OTP dialog or update it in **Manage profiles**. After two consecutive rejections, auto-fill stops and asks for the password again. |
| **Keyring is locked** or **Password not saved** | Unlock your login keyring (for example GNOME Keyring), then click **Retry save** or reconnect. To keep working without saving, click **Use once**; the VPN stays connected. |
| "Cannot reach OpenVPN 3" or "OpenVPN 3 or a system service is not ready" | Check that `openvpn3-client` is installed and its D-Bus service responds by running `openvpn3 version` and `openvpn3 configs-list`. |
| No tray icon on GNOME | GNOME requires an AppIndicator extension (such as `gnome-shell-extension-appindicator` / Ubuntu AppIndicators) to show tray icons. Without a tray, closing the window minimizes it to the taskbar instead of hiding it. |

## Configuration and uninstall

| Data | Location |
|---|---|
| Settings, usernames, favorites, saved-credential metadata | `$XDG_CONFIG_HOME/openvpn3-gui/config.json` (default `~/.config/openvpn3-gui/config.json`, mode `0600`) |
| Saved passwords | System Keyring, service `openvpn3-gui`, keyed by profile name |
| Imported VPN profiles | Managed by `openvpn3-client` |
| Start-at-login entry | `$XDG_CONFIG_HOME/autostart/openvpn3-gui.desktop` |
| WebView cache | `$XDG_CACHE_HOME/openvpn3-gui/webview` |
| Runtime lock and socket | `$XDG_RUNTIME_DIR/openvpn3-gui/` |

To uninstall the package:

```bash
sudo apt remove openvpn3-gui
```

Uninstalling removes the application binary, desktop entry, and icons. It leaves behind `~/.config/openvpn3-gui/`, Keyring entries under `openvpn3-gui`, imported profiles in `openvpn3-client`, `~/.cache/openvpn3-gui/`, and `~/.config/autostart/openvpn3-gui.desktop`. Turn off **Start at login** before uninstalling if you enabled it.

## Build and test from source

The 2.x Rust/Tauri workspace lives under `rust/` (`ovpn3-core`, `ovpn3-dbus`, and `ovpn3-desktop`). You need a Rust toolchain and Node.js (for UI tests).

On Ubuntu 24.04, you can either install the GTK 3, WebKitGTK 4.1, and AppIndicator development packages, or fetch an isolated build sysroot without `sudo`:

```bash
git clone https://github.com/phuocptworks/ovpn3-gui.git
cd ovpn3-gui/rust
./packaging/fetch-sysroot.sh
```

Build the release binary or the `.deb` package:

```bash
./packaging/build.sh --release --features desktop,tauri/custom-protocol
./packaging/build-deb.sh
```

`build-deb.sh` writes `rust/target/package/openvpn3-gui_<version>_amd64.deb` and checks it with `desktop-file-validate`, `dpkg-deb`, and `lintian`.

Run the Rust and UI test suites (no sysroot required):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --no-default-features --all-targets --locked --offline -- -D warnings
cargo test --workspace --no-default-features --locked --offline
node --test crates/ovpn3-desktop/ui/tests/ui.test.mjs
```

See [rust/packaging/README.md](rust/packaging/README.md) for sysroot paths and developer flags (`--readonly`, `--data-root`, `--fixture`).

The Python/PyQt6 1.x files at the repository root remain in the repository as 1.x history.

## License

- **Application:** [MIT License](LICENSE), Copyright (c) 2026 phuocptworks.
- **Inter fonts:** SIL Open Font License 1.1; see [assets/fonts/Inter-LICENSE.txt](assets/fonts/Inter-LICENSE.txt).
- **Feather icons:** MIT License.

This is an independent project and is not affiliated with or endorsed by OpenVPN Inc. OpenVPN is a trademark of OpenVPN Inc.
