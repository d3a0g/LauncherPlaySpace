[CmdletBinding()]
param([string]$Output)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (!$Output) { $Output = Join-Path $root 'PlaySpaceNext/test-results/performance-fixture' }
$Output = [IO.Path]::GetFullPath($Output)
New-Item -ItemType Directory -Force -Path $Output | Out-Null
$vcvars = Join-Path $root '.tools/VSBuildTools/VC/Auxiliary/Build/vcvars64.bat'
if (Test-Path -LiteralPath $vcvars) {
    $lines = & $env:ComSpec /d /s /c ('""' + $vcvars + '" >nul && set"')
    if ($LASTEXITCODE -ne 0) { throw 'MSVC environment is unavailable.' }
    foreach ($line in $lines) {
        $split = $line.IndexOf('=')
        if ($split -gt 0) {
            $name = $line.Substring(0, $split)
            if ($name -notin @('HOME', 'CODEX_HOME')) {
                [Environment]::SetEnvironmentVariable($name, $line.Substring($split + 1), 'Process')
            }
        }
    }
}
$fixture = Join-Path $root 'PlaySpaceNext/tests/performance-fixture.cpp'
Push-Location $Output
try {
    & cl.exe /nologo /std:c++17 /EHsc /O2 /MT $fixture /link /SUBSYSTEM:WINDOWS /OUT:PlaySpace.PerformanceFixture.exe d3d11.lib user32.lib
    if ($LASTEXITCODE -ne 0) { throw 'D3D fixture build failed.' }
} finally {
    Pop-Location
}
