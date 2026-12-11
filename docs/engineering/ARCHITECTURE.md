# Архитектура PlaySpace 2.4

PlaySpace работает как приложение Windows x64 на Tauri 2. Нативный EXE запускает WebView2. Rust встраивает результат Vite, а Inno Setup устанавливает его как LauncherPlaySpace.exe. Исходники и конфигурация находятся в [PlaySpaceNext](../../PlaySpaceNext).

| Уровень | Точки входа и зависимости |
| --- | --- |
| Интерфейс | index.html → src/main.tsx → App.tsx. App отвечает за библиотеку, игровой центр и переходы между страницами. NativeTools загружается динамически и открывает мастерскую, производительность, диагностику, настройки и инструменты. |
| Оформление | styles.scss задаёт основу. design-system.scss подключает текущие стили оболочки и библиотеки. AtmosphereScene выбирает ресурсы из public/atmosphere. LiveDesign загружает проверенные пакеты в выделенный кэш профиля. |
| IPC | src/api.ts вызывает команду request через Tauri. src-tauri/src/main.rs проверяет операции по разрешённому списку и передаёт их службам Rust. Tauri capabilities ограничивают вызовы окна и файловых диалогов. |
| Библиотека и продакшен | Обнаружение игр, профили, запуск, сохранения, моды, Steam, графика и загрузки хранят локальное состояние в профиле. Длительные операции используют фоновые задачи и проверки путей. |
| Интеграции Windows | Credential Manager хранит ключ Steam, реестр определяет установленные игры и компоненты. DXGI, PDH, WDDM и ETW обеспечивают телеметрию, а журналы Windows и состояние файлов используются Доктором. |
| Подписанный контент | remote.rs обслуживает подписанные настройки, переводы и каталоги. Встроенные JSON в remote/ и src-tauri/catalog дают исходные значения. live_design.rs проверяет отдельный формат и отдельный набор разрешений для оформления. |
| Выпуск | Cargo и Tauri собирают EXE. Build-PlaySpace2Release.ps1 упаковывает его вместе с лицензиями в Inno и ZIP, формирует два канала манифестов и подписывает пакет 2.x. |

Профиль 2.x находится в %LOCALAPPDATA%/io.playspace.next.local. Импорт 1.x копирует библиотеку из %LOCALAPPDATA%/GameLauncherPRO. Идентификатор Inno и прежний манифест используются для перехода со старого установщика. Миграционный тест собирает старый установщик из installer/LauncherPlaySpace.iss и использует сохранённый payload 1.0.6.

Инструкции и ограничения описаны в [разработке](../../DEVELOPMENT.md), [обновлениях](../2.0/UPDATES.md), [совместимости 2.4](../2.4/COMPATIBILITY.md) и [архитектуре Live Design](../redesign/LIVE_DESIGN_ARCHITECTURE.md).

История WinForms доступна по [заметкам выпусков](../../CHANGELOG.md) и в Git. Для сопровождения сохранены [отчёт об асинхронном коде 1.x](ASYNC-AUDIT.md), [пользовательские руководства 1.x](../features) и [история проекта](GIT-HISTORY.md).

## English

The Windows app uses a Tauri host, a React UI and Rust services. The install package includes the Vite bundle embedded in the EXE. The updater, remote configuration and Live Design have separate verification paths. The current profile, supported 1.x library import and release channel formats are documented in the links above.
