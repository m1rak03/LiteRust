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

## Install or build

LiteRust targets Windows 10 and 11 x64 with Microsoft Edge WebView2 Runtime. Download the installer and checksum from the same release. Use Windows Default Apps to associate HTTP and HTTPS with LiteRust. [Releases](https://github.com/m1rak03/LiteRust/releases) · [Installation](docs/INSTALLATION.md)

Install Rust and Visual Studio Build Tools with C++ tools and the Windows SDK. From the repository root run:

~~~powershell
cargo test --locked
cargo build --locked --release
~~~

Interface tests are in tools. LiteRust uses the [MIT license](LICENSE). Third-party notices are in vendor. [Security](SECURITY.md)
