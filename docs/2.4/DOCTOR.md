# Doctor

## Русский

Быстрая проверка собирает сведения о Windows, памяти, томах, видеодрайвере и игровых компонентах. Для выбранной игры проверяет путь, папку сохранений, доступный игровой манифест .NET и недавние события запуска. Полная диагностика дополнительно читает доступные SMART-показатели и состояние томов, проверяет часть известных журналов игр и хеши управляемых файлов.

Подтверждённое отсутствие EXE и совпадение полного пути в событии Windows дают сильное доказательство наблюдаемого факта. Совпадение имени EXE или общий код завершения служат поводом проверить причину. Один код сбоя не устанавливает неисправный драйвер или конфликт модов. У каждого результата показаны источник и уверенность.

- Кеш обложек, путь локальной игры и восстановление поддерживаемого конфига используют предпросмотр. Одноразовое подтверждение проверяет, что параметры и файлы не изменились.
- Проверка Steam передаётся штатному клиенту. Моды обслуживаются через существующую мастерскую, где проверяются владение файлами, исходная версия, хеши и резервные копии.
- Windows Reliability Monitor и страницы Microsoft и производителей открываются отдельными действиями.
- JSON-отчёт показывает предпросмотр и исключает пути, названия игр, внутренние идентификаторы и текст системных журналов. Папку и имя файла выбирает пользователь.

## English

Quick scan checks Windows resources, volumes, graphics and components. For the selected game it also checks launch and save paths, known .NET manifests and recent game launch evidence. Full scan adds available Storage/SMART information, supported game logs and checksum checks of managed mod files.

Doctor distinguishes read failures, missing evidence, confirmed observations and possible causes. Each finding includes its source and confidence. Local corrections use a review and a single-use confirmation, and supported file changes can be rolled back. Store verification is handled by the store client. Mod repair uses the existing package review in Mod Workshop. Exported JSON excludes game identifiers, full paths and raw log data.


В установщике и ZIP 2.4.0 есть проверенный bootstrapper Microsoft WebView2. Doctor показывает издателя и запускает его после подтверждения. Системное окно разрешений и выбор дальнейших действий остаются у Windows и Microsoft.

The packaged 2.4.0 build includes the verified Microsoft WebView2 bootstrapper. Doctor shows its publisher before opening it after confirmation.
