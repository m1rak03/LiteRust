# LiteRust

[Русский](README.md)

LiteRust is a Windows browser built with Rust, Tao, Wry and Microsoft WebView2. Separate profiles keep work and personal browsing apart. Workspaces within a profile share site logins.

![LiteRust on Windows](docs/assets/alpha7/home.png)

[View settings, VPN and print preview](docs/screenshots.md)

The browser supports ordinary and private windows, tab groups, Split View, bookmarks, downloads, local notes and an address bar with local suggestions. Settings, appearance, accounts, password preferences, downloads, bookmarks and history have internal addresses. Opening a service page again selects the existing tab.

Both the address bar and home search offer local matches. With history enabled, click an empty field to see recent queries from your current engine. Use the arrow keys to select, Tab to complete, Enter to open and Esc to dismiss. Settings → Search engine → Show suggestions from my search engine as I type is off by default. Enabling it sends eligible phrases of three or more characters to your chosen engine before you press Enter. Private windows skip history and online suggestions.

Drag home widgets to rearrange them or use their corner handles to resize them. The appearance editor supports background and accent colors, individual control colors, named palettes and JSON import and export. Restore theme colors clears the active palette, manual colors and the current workspace accent while keeping your named palettes.

The toolbar VPN button controls a configured server. Browser proxy mode uses Xray and system tunnel mode uses sing-box. Password preferences can enable WebView2 save and update prompts. Previously saved credentials can remain available when saving is disabled. Google Password Manager and Yandex ID open as websites. Store extension installation and cross-browser password sync are unavailable in this version.

Ctrl+P opens WebView2 print preview. Available printer settings depend on the Windows driver. Under Tools → Print, select Save PDF to export with custom headers and footers, A4 or Letter paper, portrait or landscape orientation, 25–200% scale, and 0–40 mm margins. A paper diagram shows the layout before export. In the calculator, press = to start the next calculation with the previous result.

## Office Center (0.21.0)

Open Tools → Office Center to work in a separate, local service tab rather than printing the current website.

- **Documents:** edit text, headings, lists, basic formatting, tables and constrained static PNG images. Save explicitly to a local file, then reopen it; unsaved edits are protected when changing documents.
- **Sheets:** a single sheet with basic calculations, including SUM and AVERAGE, and CSV exchange. CSV imports treat formulas as text by default; the native local sheet format retains formulas. DOCX/XLSX import and export support a limited compatible subset; XLSX transfers values as text.
- **Print and PDF:** a dedicated document preview with A4/Letter, portrait or landscape, 0–40 mm margins, PDF export and a system dialog for explicit printer selection. Open a selected local PDF in an isolated viewer; available viewer features depend on WebView2.
- **Review before export:** Clean export suggests redacting potentially sensitive text in a separate copy. Review the whole result and confirm before saving; suggestions can be wrong or miss data. Transfer a selected passage from a normal webpage to a local sheet with its URL and date only after confirmation.

Ctrl+P still targets the active ordinary webpage. Office Center does not claim full Microsoft Office compatibility and never prints automatically. [0.21.0 release notes](docs/releases/0.21.0.md) · [Acceptance scenarios (Russian)](docs/office-center-acceptance.ru.md)

## Navigation and work (0.22.0)

- History → Tree: branch new visits without inventing relationships between old history records.
- Tools → Work center: goals, reading queue, deferred items, decisions and task checkpoints with separate restoration.
- Tools → Quotes and snapshots: save exact text, compare snapshots, locate quotes and keep local notes. Bookmark checks are explicitly enabled for a revisit, not run in the background.

Linked headings in Split View use explicit controls; automatic wheel synchronization, experimental source-based grouping and drawing over a page are not enabled in the stable release. [0.22.0 release notes and limitations](docs/releases/0.22.0.md).

## Install or build

LiteRust targets Windows 10 and 11 x64 with Microsoft Edge WebView2 Runtime. Download the installer and checksum from the same release. Use Windows Default Apps to associate HTTP and HTTPS with LiteRust. [Stable 0.22.0](https://github.com/m1rak03/LiteRust/releases/tag/v0.22.0) · [All releases](https://github.com/m1rak03/LiteRust/releases) · [Installation](docs/INSTALLATION.md)

Install Rust, Python 3.11+ and Visual Studio Build Tools with C++ tools and the Windows SDK. From the repository root run:

~~~powershell
cargo test --locked
cargo build --locked --release
python -B tools/fetch-xray.py --output target/release/xray.exe
~~~

The last command stages Xray-core v26.11.9 for browser VPN, verifying SHA-256 for both the downloaded archive and its executable. Packaging fails if verified bytes cannot be obtained. The browser does not download Xray at startup.

Interface tests are in tools. LiteRust uses the [MIT license](LICENSE). Third-party notices are in vendor. [Security](SECURITY.md)
