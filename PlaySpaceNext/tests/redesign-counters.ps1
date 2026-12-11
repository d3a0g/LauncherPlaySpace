param([int]$LauncherId)
$global:ProgressPreference='SilentlyContinue'
$tree = [System.Collections.Generic.HashSet[int]]::new()
$null = $tree.Add($LauncherId)
$list = Get-CimInstance Win32_Process
for ($depth = 0; $depth -lt 7; $depth++) {
  foreach ($entry in $list) { if ($entry.Name -ne "PlaySpace.Redesign.Fixture.exe" -and $tree.Contains([int]$entry.ParentProcessId)) { $null = $tree.Add([int]$entry.ProcessId) } }
}
$cpu = 0.0
$memory = 0L
$privateBytes = 0L
foreach ($process in (Get-Process -Id @($tree) -ErrorAction SilentlyContinue)) {
  $cpu += $process.CPU
  $memory += $process.WorkingSet64
  $privateBytes += $process.PrivateMemorySize64
}
$gpu = $null
$vram = $null
try {
  $patterns = ('pid_(' + ((@($tree) | ForEach-Object { [string]$_ }) -join '|') + ')_')
  $counters = Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUEngine -ErrorAction Stop
  $main = $counters | Where-Object { $_.Name -match $patterns -and $_.Name -match 'engtype_(3D|Copy|Video)' }
  $gpu = [double](($main | Measure-Object -Property RunningTime -Sum).Sum)
  $vram = [long]((Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUProcessMemory -ErrorAction Stop |
    Where-Object { $_.Name -match $patterns } | Measure-Object -Property DedicatedUsage -Sum).Sum)
} catch {}
@{cpu=$cpu;memory=$memory;privateBytes=$privateBytes;gpu=$gpu;vram=$vram;cores=[Environment]::ProcessorCount;ms=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds();pids=@($tree)} | ConvertTo-Json -Compress
