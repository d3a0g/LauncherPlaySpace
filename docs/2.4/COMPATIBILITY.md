# Матрица совместимости / Compatibility matrix

| Конфигурация / Configuration | Состояние / Status | Ограничение / Limit |
|---|---|---|
| Windows 11 x64, Ryzen 5 3600, Radeon RX 5600 XT, ASRock B450M Steel Legend, 16 ГБ | Получены реальные данные в WebView2 | Драйвер AMD 32.0.21045.29003. Часть датчиков отсутствует |
| Intel PresentMon 2.6.1, D3D11, Windows 11 x64 | Реальная пробная трассировка | Поддержка ETW зависит от конкретного процесса и его прав |
| RX 5700 XT, ASRock B450 Steel Legend | Отдельного стенда нет / Separate test machine unavailable | Полученный результат на RX 5600 XT относится к проверенной конфигурации |
| Windows 10 x64 | Целевая платформа / Target platform | Нужен отдельный прогон, WebView2 и поддерживаемый WDDM |
| NVIDIA, Intel, гибридная графика / hybrid graphics | DXGI и PDH реализованы / DXGI and PDH paths implemented | Реальные стенды отсутствуют. VRAM и температура зависят от драйвера |
| LibreHardwareMonitor WMI | Опциональный путь / Optional path | Требуется уже работающий провайдер WMI. Сопоставление неоднозначных сенсоров пропускается |
| Встроенные профили / Graphics presets | Поддерживаемая конфигурация Unreal / Recognized Unreal configuration | Существующий редактор Cyberpunk сохраняется. Автоматические пресеты для неизвестных конфигов недоступны |
| Игры с античитом / Anti-cheat games | Без режима совместимости через вмешательство / ETW only for frames | При отказе процесс продолжает работать, остальные показатели собираются |
