# Подготовка выпуска LiteRust / Release preparation

**Источник версии:** `[package].version` в корневом `Cargo.toml`. Скрипт читает настоящий TOML, сверяет номер именно локального пакета `literust-browser` с `Cargo.lock` и отклоняет несовместимую версию до сборки. Скрипты сборки, NSIS, имя установщика, имя ZIP, тег, путь release notes и метку новой сборки в benchmark больше не редактируют вручную.

## Обычный выпуск

1. В рабочей ветке измените только значение `[package].version` в `Cargo.toml` на выбранную версию SemVer. Сборка не выбирает за вас, увеличивать ли patch, minor или номер alpha. Исторические документы и эталон обновления не заменяйте.
2. Обновите автоматически генерируемый `Cargo.lock`: выполните `cargo check --no-default-features --lib` без флага `--locked` в рабочей копии. Проверьте diff: при простой смене номера должна измениться версия локального пакета, а не дерево зависимостей. Затем вернитесь к обычным проверкам с `--locked`. Не запускайте общий `cargo update` лишь для смены номера.
3. Получите путь заметок и создайте содержательный файл при помощи редактора. Не нужно повторно вводить номер версии:
   ```powershell
   $notes = python -B tools/release_metadata.py --notes-path
   if ($LASTEXITCODE -ne 0) { throw 'Проверьте Cargo.toml и Cargo.lock' }
   # В $notes уже правильный относительный путь. Создайте/отредактируйте этот файл.
   Write-Output $notes
   ```
   Опишите реальные изменения, исполненные тесты, известные ограничения и условия обновления (RU/EN по практике проекта). Пустые или отсутствующие заметки блокируют выпуск.
4. Выполните локальные проверки из корня репозитория (Python 3.11+ и Git):
   ```powershell
   python -B tools/release_metadata.py
   python -B -m unittest discover -s tools -p test_release_metadata.py -v
   python -B tools/release_metadata.py --plan
   cargo test --locked --no-default-features --lib
   ```
   Первый вызов показывает все пути и имена. `--plan` не обращается к GitHub: он учитывает **локальные** теги. Для окончательного решения CI использует полную историю и теги при запуске. Сборка архива исходников как раньше: `python -B tools/package-source.py --output-dir ../output` (вне дерева исходников). Архив исходников не заменяет установщик.
5. Если всё готово к публикации, сопровождающий включает manifest, lock-файл, заметки и сами изменения в проверенный PR. Публикация запускается после изменения активной версии или её заметок в `main` (или явного `workflow_dispatch` на `main`). Исправление только версии корневого пакета в устаревшем lock-файле повторно запускает проверку. Правки старых заметок и обновления зависимостей без смены версии сами по себе не запрашивают релиз.

## Что делает CI

- План фиксирует SHA события, разбирает manifest/lock, проверяет наличие непустых заметок и отсутствие локального тега. Непригодный SHA базы не трактуется как новый выпуск. Если историю force-push уже нельзя прочитать, сначала разберите состояние ветки, затем при необходимости запустите ручную проверку на `main`.
- Windows-задача проверяет тот же SHA. Имя тега, build assets и версия для `makensis /DLITERUST_VERSION=…` берутся из плана. Сохраняются текущие тесты Rust, native UI/WebView2, установка поверх работающего браузера, сохранность профиля и проверка удаления в изолированном Windows runner. Дополнительно сверяется зарегистрированный `DisplayVersion`.
- Два сборочных запроса одного тега не публикуются одновременно. Перед созданием GitHub release проверяется наличие удалённого тега. Если сеть/доступ не позволяют проверить удалённое состояние, процесс останавливается. Теги и существующие активы скрипты не удаляют, не передвигают и не заменяют. Тип выпуска определяется автоматически по SemVer: версия с суффиксом предварительного выпуска (alpha, beta, rc и другие prerelease-идентификаторы) получает `--prerelease`; версия без такого суффикса публикуется как обычный стабильный выпуск (`--latest`), в том числе при наличии build metadata после `+`. Тип не влияет на обязательные проверки.
- Перед публикацией SHA256SUMS.txt вычисляется для точного EXE и ZIP, переданных в GitHub Releases. Отсутствие любого из них блокирует выпуск.
- Совпадение имени тега **не доказывает** наличие опубликованного релиза или всех файлов. При уже существующем теге повторный запуск ничего не публикует. Сравните SHA тега с проверенной сборкой, откройте GitHub Releases, проверьте черновик/публичную запись, установщик, архив исходников и `SHA256SUMS.txt`. Если обнаружен «осиротевший» тег, частичная загрузка или чужой SHA, решение по восстановлению принимает сопровождающий; автоматического перезаписывания нет. Для исправленного содержимого обычный путь — новый номер версии.
- Эталон обновления `UPGRADE_BASELINE` — известный старый установщик, а не версия текущего выпуска. Его меняют только при пересмотре сценария совместимости. При вызове `tools/benchmark-release-windows.ps1` отдельно аргументы `-OldExe`, `-NewExe` по-прежнему достаточны (подписи reference/candidate); CI передаёт точные `-OldVersion` и `-NewVersion`.

## Проверка параметров NSIS без ручного ввода версии

Если на изолированной Windows-машине уже подготовлены **все** существующие входы для установщика, команда получения версии такая же, как в CI:
```powershell
$raw = python -B tools/release_metadata.py
if ($LASTEXITCODE -ne 0) { throw 'Release preflight failed' }
$m = $raw | ConvertFrom-Json
& "${env:ProgramFiles(x86)}/NSIS/makensis.exe" "/DLITERUST_VERSION=$($m.version)" packaging/setup.nsi
if ($LASTEXITCODE -ne 0) { throw 'Installer compilation failed' }
```
Компиляция NSIS не является проверкой установки. Не запускайте тестовый сценарий смены версии/удаления или системного VPN на основном профиле пользователя.

**English quick guide:** Change only `[package].version`, refresh the generated lock using Cargo, obtain the release-note path with `python -B tools/release_metadata.py --notes-path`, write the notes and run the offline tests above. CI derives all release identifiers from the manifest, verifies the same commit on Windows, and never overwrites an existing tag. Versions with a SemVer prerelease component are published with --prerelease; stable versions are published without that flag and marked latest. The historical upgrade baseline remains intentional.
