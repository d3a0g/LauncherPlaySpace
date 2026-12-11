# Performance

## Русский

В разделе Performance доступны сведения об оборудовании, текущая нагрузка, интервалы графиков 1, 5 и 15 минут и последние отсчёты активной записи. Сбор останавливается после закрытия панели или истечения видимости, если PlaySpace не записывает игру. Настраиваются опрос датчиков и обновление графиков от 1 до 10 секунд.

### Источники

- DXGI обнаруживает адаптеры и объём памяти. Запуск пробы D3D11 определяет доступный уровень функций, а системные DLL определяют версию установленной среды.
- Windows PDH собирает счётчики WDDM и дисков. Загрузка GPU — максимум среди сумм загрузки отдельных движков. VRAM — выделенная память всего адаптера. RAM и скорости сети относятся ко всей системе.
- D3DKMT предоставляет температуру, частоты, скорость вентилятора и процент целевой мощности при поддержке драйвером. Температурное предупреждение требует порог WDDM и превышение в течение 30 секунд.
- Можно включить чтение уже запущенного LibreHardwareMonitor из локального пространства WMI. Имена и типы датчиков сопоставляются с оборудованием, а неоднозначные соответствия пропускаются.
- Сбор FPS использует консольный Windows x64 PresentMon 2.6.1 и ETW. [Выпуск PresentMon](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1)

### Методика кадров

| Метрика | Расчёт |
|---|---|
| Текущий FPS | 1000 / среднее время кадра в последней непустой секундной корзине |
| Средний FPS | 1000 / среднее по принятым интервалам FrameTime в миллисекундах |
| Медианный FPS | 1000 / медиана FrameTime |
| Минимальный и максимальный FPS | 1000 / наибольший и наименьший интервал |
| 1% Low и 0.1% Low | 1000 / среднее самых медленных ceil(N / 100) или ceil(N / 1000) кадров. Требуются 100 и 1000 интервалов соответственно |
| P95 и P99 FrameTime | Выборка с ближайшим порядковым рангом по возрастанию |
| Выраженные скачки | Интервалы от 50 мс и не меньше двукратной медианы |

Учитываются только строки подтверждённого PID. Сохраняется поток с наибольшим числом валидных интервалов. Кадры с явными маркерами генерации учитываются отдельно. При отсутствии маркеров тип кадра остаётся неизвестным. Эти показатели описывают кадры приложения. Измерение фактически отображённого пользователю FPS требует отдельной методики. Потери ETW отмечаются как неполные данные. Запись кадров ограничена четырьмя часами, шестью потоками и 300 000 интервалов на поток. Сводные графики используют до 600 корзин.

При сравнении повторите сцену при одинаковой версии игры, драйвере, оборудовании и длительности. Метрики с разной методикой не вычитаются. Значения из UI графики описывают профиль PlaySpace. Он может отличаться от настроек, которые игра фактически приняла.

## English

Performance uses DXGI and Direct3D for adapter capabilities, PDH for WDDM and storage counters, Windows memory and network statistics, and D3DKMT for supported temperature and clock sensors. Optional LibreHardwareMonitor WMI readings require an existing running provider. Missing or ambiguous readings stay empty.

Frame rate uses verified PresentMon by PID. Average is 1000 divided by mean frame time, median uses the median interval, and min/max use reciprocal extreme intervals. Low percentiles invert the mean of the slowest 1% or 0.1% of intervals, with minimum sample sizes of 100 or 1,000. P95/P99 use nearest rank. Spikes are intervals at least 50 ms and twice the median. Identified generated frames are tracked separately. The selected stream is the swap chain with the most valid intervals. ETW drops produce a partial result. [PresentMon console reference](https://github.com/GameTechDev/PresentMon/blob/v2.6.1/README-ConsoleApplication.md)

Charts offer 1, 5 and 15 minute windows and the active recording. Benchmark starts with an optional warm-up and records the selected duration. Reproduce the scene manually. Session comparison qualifies differences in hardware, drivers, scene, duration and measurement method.


DXCore рассматривается как дополнительный источник сведений об адаптере. NVML и ADLX предоставляют показатели конкретных производителей и зависят от драйвера. Базовые счётчики PlaySpace работают через Windows. Для дополнительных датчиков предусмотрен отдельный пользовательский выбор LibreHardwareMonitor.

[PDH](https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhgetformattedcounterarrayw) · [D3DKMT](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dkmthk/ns-d3dkmthk-_d3dkmt_adapter_perfdata) · [DXCore](https://learn.microsoft.com/en-us/windows/win32/dxcore/dxcore) · [NVML](https://developer.nvidia.com/management-library-nvml) · [ADLX](https://gpuopen.com/adlx/) · [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor)
