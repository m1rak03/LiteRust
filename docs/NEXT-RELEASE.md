# Очередь следующего обновления LiteRust

План цикла 0.23; задачи выполняются в указанном порядке.

1. Разделить `src/main.rs` на модули без изменения поведения.
2. Не хранить `xray.exe` в репозитории: скачивать фиксированную версию при сборке с проверкой SHA-256.
3. Убрать `release-source/` с ZIP-архивами.
4. Сравнить ОЗУ и размер с Edge и добавить результаты в README.
5. VPN-хаб: понятные ошибки, почему ключ не подошёл, и проверка подключения.

Статус: пункт 1 объединён в main ([#62](https://github.com/m1rak03/LiteRust/pull/62)); пункт 2 объединён в main ([#63](https://github.com/m1rak03/LiteRust/pull/63)): сборка получает проверенный Xray, старый EXE сохранён. Пункт 3 объединён в main ([#64](https://github.com/m1rak03/LiteRust/pull/64)) без удаления: шесть исторических ZIP остаются в Git, новые архивы исходников не включают их, новые локальные ZIP в этой папке игнорируются. Пункт 4 объединён в main ([#65](https://github.com/m1rak03/LiteRust/pull/65)): реальные [замеры Windows CI](https://github.com/m1rak03/LiteRust/actions/runs/52864248182) внесены в README, [данные](benchmarks/edge-2026-12-30.json) сохранены; повторный [контрольный замер](https://github.com/m1rak03/LiteRust/actions/runs/52876790996) и [проверки main](https://github.com/m1rak03/LiteRust/actions/runs/52880606202) прошли. Пункт 5 объединён в main ([#66](https://github.com/m1rak03/LiteRust/pull/66)): диагностика импорта, переключения и ручная HTTPS-проверка активного маршрута; [Core/UI/Windows проверки main](https://github.com/m1rak03/LiteRust/actions/runs/52888245901) прошли. Проверка не означает подтверждение всех приложений Windows или действительности учётных данных VPN.

Все пять пунктов выполнены (исторические файлы сохранены). Стабильная Windows-версия остаётся 0.22.1. Отдельная тестовая [Android 0.23.0-alpha.1](https://github.com/m1rak03/LiteRust/tree/dot/android-023-alpha.1) собрана и прошла 8/8 тестов на эмуляторе Android 15 x86_64 ([CI](https://github.com/m1rak03/LiteRust/actions/runs/52893299419)); ARM64 собрана, но не проверена на физическом устройстве. Это не стабильный релиз и не обновление Windows.

---

# 0.13.0-alpha.1 validation notes

Features: in-place upgrade with graceful browser close; independent new-tab design; background file/HTTPS URL; stable animated tabs and motion toggle; compact tabs, clock/greeting visibility and background dimming; built-in SVG icons and custom PNG icons for actions, shortcuts and Windows app identity.

VPN: browser-only Xray HTTP proxy or additional elevated sing-box 1.14.4 TUN helper routing Windows through Xray SOCKS. The helper is owned through a Windows kill-on-close job and parent control connection. Closing LiteRust/disconnecting restores ordinary Windows networking; this is not a persistent system kill switch. UDP support depends on the upstream node. Transport hostnames/SNI are preserved when pinning the VPN endpoint before TUN startup. Private windows do not create a second system tunnel.

Source for the separately distributed unmodified sing-box core and license are in vendor/sing-box/SOURCE.txt. Binary download SHA-256 is verified by the release workflow.

Local validation: Rust tests, Windows-target Clippy, Chromium UI tests. Windows release gate additionally validates native TUN-to-SOCKS TCP routing on reserved benchmark addresses only, cleanup, startup, upgrade from running 0.12 preserving settings, and uninstall. This does not prove connectivity with every VPN subscription, UDP service or Windows configuration.

Tor bridges remain unfinished and are NOT included. Releases do not self-download in the background; users run the new installer to upgrade.
