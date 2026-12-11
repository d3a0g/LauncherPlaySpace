# Разработка PlaySpace 2.x / Development

Сборка PlaySpace 2.4 для Windows x64 включает React 19, TypeScript, SCSS, Vite, Rust и Tauri 2. [Архитектура](docs/engineering/ARCHITECTURE.md) · [Публичные выпуски](https://github.com/d3a0g/playspace-releases/releases/latest).

## Среда и запуск

Нужны Windows 10/11 x64, Node.js 22.12+ или 24, Rust stable x86_64-pc-windows-msvc, Visual Studio Build Tools с C++ и Windows SDK, Microsoft Edge WebView2 Runtime. Версии пакетов берутся из package-lock.json и Cargo.lock.

Из каталога PlaySpaceNext выполните:

    npm ci
    npm run tauri dev

Веб-предпросмотр запускается командой npm run dev. Для IPC, профиля Windows и игровых операций открывайте нативное окно Tauri. Для рабочих копий с инструментами в .tools предусмотрен tools/Start-PlaySpaceNext.ps1.

## Очистка файлов сборки

Запустите сценарий из корня проекта. Сначала он покажет кандидатов и оценку занимаемого места. Для удаления используйте второй вызов.

    powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\cleanup-dev-artifacts.ps1
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\cleanup-dev-artifacts.ps1 -Apply

Сценарий проверяет маркеры Cargo, npm, Vite и TypeScript. Он пропускает деревья с отслеживаемыми файлами, ссылками или признаками профиля, ключа либо релизного пакета. Параметр -WhatIf доступен вместе с -Apply. Расчёт места исключает файлы с оставшимися жёсткими ссылками.

Для возобновления разработки из PlaySpaceNext выполните npm ci. Cargo восстановит зависимости из Cargo.lock при следующем запуске. При наличии локальных инструментов и кэша используйте tools/Start-PlaySpaceNext.ps1. Пакеты в каталоге релизных артефактов доступны сразу после очистки.

## Проверки

Из каталога PlaySpaceNext:

    npm test
    npm run build
    cargo check --locked --manifest-path src-tauri/Cargo.toml
    cargo test --locked --manifest-path src-tauri/Cargo.toml
    cargo clippy --locked --manifest-path src-tauri/Cargo.toml
    npm run tauri -- build --no-bundle

npm run build проверяет TypeScript и собирает Vite. Для проверок окон, IPC и системных функций используйте Windows/WebView2 и сценарии из tests/. Им нужны собранный EXE и Playwright. Укажите файл через PLAYSPACE_NEXT_EXE и пакет Playwright через PLAYSPACE_PLAYWRIGHT_PACKAGE при установке инструментов вне проекта.

- desktop.cjs проверяет базовые действия с библиотекой, обложками, настройками и IPC на своём профиле.
- redesign-desktop.cjs проверяет маршруты, сцены и размеры окна. Снимки по умолчанию сохраняются в test-results/redesign-report. PLAYSPACE_TEST_REPORT_DIR задаёт папку для отдельного прогона.
- performance-desktop.cjs проверяет мониторинг, запись, Доктора, экспорт и восстановление. Подготовьте D3D11-фикстуру через tools/Build-PlaySpacePerformanceFixture.ps1. Для измерения FPS задайте путь к проверенному PresentMon.
- remote-config.cjs проверяет подпись конфигурации, зафиксированный кэш и резервный режим. remote-live.cjs и teardown.cjs требуют доступа к публичным службам. Используйте изолированный профиль.

Минимальный размер окна в tauri.conf.json — 640×480. Отдельно проверяйте RU/EN, увеличение текста, минимальное окно, настройки уменьшения движения и полный выход. [Галерея 2.4](docs/SHOWCASE.md).

## Профили и импорт

Профиль выпуска находится в %LOCALAPPDATA%/io.playspace.next.local, debug-профиль — в PlaySpaceNext/.local-data. Для тестов задайте PLAYSPACE_NEXT_PROFILE на отдельный каталог. Импорт 1.x копирует библиотеку из %LOCALAPPDATA%/GameLauncherPRO и сохраняет неизвестные поля. Настройки и ключи остаются в старом профиле. Steam использует Windows Credential Manager.

## Пакет Windows и обновления

Cargo производит playspace-next.exe. Упаковка называет его LauncherPlaySpace.exe. Выпуск содержит LauncherPlaySpace-<версия>-Setup.exe и LauncherPlaySpace-<версия>-win-x64.zip. tools/Build-PlaySpace2Release.ps1 проверяет подпись Microsoft WebView2 Bootstrapper, собирает Inno и ZIP, добавляет лицензии, подписывает установщик для канала обновлений и записывает SHA256SUMS.txt.

При раздельной подготовке укажите -SkipBuild, -BinaryPath, -ResourcesRoot и -OutputDirectory. Используйте пустую папку для нового кандидата. tools/Test-PlaySpace2Installer.ps1 принимает -Version, -PreviousVersion, -ResourcesRoot и -ReleaseDirectory. Он проверяет отдельный AppId, старые установки 1.0.6/2.x и сохранение профилей.

Канал 2.x проверяет подпись и подписанный номер версии из latest-v2.json. Совместимый переход с 1.x использует latest.json и SHA-256. Ключ Tauri хранится в src-tauri/update-public-key.pub, а ключ подписи владельца защищает Windows DPAPI. Windows Authenticode требует отдельной проверки.

Проверьте EXE, установщик, ZIP, манифесты, хеши и подпись до привязки пакетов к коммиту. Проверьте обновление с предыдущего опубликованного клиента с отдельным профилем. [Механизм обновлений](docs/2.0/UPDATES.md) · [Подготовка Live Design](docs/LIVE_DESIGN_PUBLISHING.md).

## Совместная работа

Проверьте ветку и состояние Git. Сохраняйте незакоммиченные правки и локальные артефакты пользователя. Личные библиотеки, токены, закрытые ключи, обращения поддержки и архивы переписки храните вне Git. Используйте тестовые игры и настройки для действий с файлами.

**English:** Use Node, Rust MSVC, Windows C++ Build Tools, and WebView2. Build from PlaySpaceNext and run the Windows tests with isolated profiles. The Inno installer and ZIP come from Build-PlaySpace2Release.ps1. Verify the signed update and legacy upgrade before considering publication.
