[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Compiler,
    [Parameter(Mandatory)][string]$PreviousExe,
    [Parameter(Mandatory)][string]$OutputRoot
)
# No production install, registration, shortcuts, WebView bootstrap, or launcher startup.
# Run the marker logic with a synthetic 2.4.1 PE in a unique, disposable folder.
$ErrorActionPreference = 'Stop'
$source = Join-Path (Split-Path -Parent $PSScriptRoot) 'PlaySpace2.iss'
$template = [IO.File]::ReadAllText($source)
$id = [Guid]::NewGuid().ToString('N')
$work = [IO.Path]::GetFullPath((Join-Path $OutputRoot "installer-origin-$id"))
$payload = Join-Path $work 'fixture'
$marker = 'playspace-install-origin.txt'
$fixture = Join-Path $payload 'LauncherPlaySpace.exe'
$results = [Collections.Generic.List[object]]::new()
if ((Get-Item -LiteralPath $PreviousExe).VersionInfo.FileVersion -notmatch '^2\.4\.0(\.0)?$') {
    throw 'Pass a genuine 2.4.0 executable as the prior binary fixture.'
}
[void][IO.Directory]::CreateDirectory($payload)
$probe = @'
using System.IO;
[assembly: System.Reflection.AssemblyFileVersion("2.4.1.0")]
class MarkerProbe {
    static void Main() {
        if (File.Exists("playspace-install-origin.txt"))
            File.Copy("playspace-install-origin.txt", "restart-witness.txt", true);
    }
}
'@
[IO.File]::WriteAllText((Join-Path $work 'Probe.cs'), $probe)
& (Join-Path $env:SystemRoot 'Microsoft.NET\Framework64\v4.0.30319\csc.exe') '/nologo' '/target:winexe' "/out:$fixture" (Join-Path $work 'Probe.cs')
if ($LASTEXITCODE) {throw 'Could not compile local marker probe.'}
$fixtureHash = (Get-FileHash -LiteralPath $fixture).Hash
[IO.File]::WriteAllText((Join-Path $payload $marker), 'stale-payload')
$defines = @('/DAppVersion=2.4.1', "/DPayloadDir=$payload", "/DBuildOutput=$work", "/DWebViewBootstrap=$fixture")
# Validate the unmodified production script and its conditional smoke branch.
foreach ($build in @('production', 'smoke')) {
    $flags = @('/O-')
    if ($build -eq 'smoke') { $flags += '/DSmokeTest' }
    & $Compiler @flags @defines $source *> (Join-Path $work "compile-$build.log")
    if ($LASTEXITCODE) {throw "Template compile failed in $work"}
}
# The script under test supplies its actual detection, persistence, uninstall callbacks
# and downgrade check. Redirect only environmental probes to the disposable directory.
$files = [regex]::Match($template, '(?ms)^\[Files\].*?(?=^\[Icons\])').Value
$run = [regex]::Match($template, '(?ms)^\[Run\].*?(?=^\[Code\])').Value
$run = $run.Replace('Filename: "{app}\{#AppExe}"', 'Filename: "' + $fixture + '"').Replace('Flags: nowait', 'Flags: waituntilterminated runhidden')
$code = [regex]::Match($template, '(?ms)^const\r?\n  WebViewClient.*$').Value
$code = $code.Replace('{localappdata}', '{app}\..\profile')
$code = $code.Replace('LauncherPlaySpace.PlaySpace2.LocalSmoke_is1', "PlaySpace.OriginTest.$id")
$code = $code.Replace('if not WebViewInstalled then', 'if False then')
$harness = @"
#define AppExe "LauncherPlaySpace.exe"
#define SmokeTest
[Setup]
AppId=PlaySpace.OriginTest.$id
AppName=Offline origin test
AppVersion=2.4.1
DefaultDirName=$work\test\app
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CreateUninstallRegKey=no
CloseApplications=no
RestartApplications=no
UsePreviousAppDir=no
UsePreviousTasks=no
OutputDir=$work
OutputBaseFilename=OriginProbe
Compression=none
$files
$run
[Code]
procedure UpdateInstallerProgress(Current, Maximum: Integer);
begin
end;
$code
"@
if (!$code -or !$files -or !$run.Contains('Filename: "' + $fixture + '"') -or
    $harness -match '(?im)^\[(Icons|InstallDelete|Registry)\]|if not WebViewInstalled then|\{localappdata\}') {
    throw 'Test isolation precondition failed.'
}
$testIss = Join-Path $work 'Test.iss'
[IO.File]::WriteAllText($testIss, $harness, [Text.UTF8Encoding]::new($true))
& $Compiler @defines $testIss *> (Join-Path $work 'compile-probe.log')
if ($LASTEXITCODE) {throw "Probe build failed in $work"}

function Assert-Marker([string]$Path, [string]$Expected) {
    if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($Path)) -cne
        [Convert]::ToBase64String([Text.Encoding]::ASCII.GetBytes($Expected))) {
        throw "Unexpected marker or encoding in $Path"
    }
}

function Test-OriginCase([string]$Name,[string]$Expected,[string]$Scenario = $Name) {
    $folder = Join-Path $work $Name
    $app = Join-Path $folder 'app'
    $profile = Join-Path $folder 'profile\io.playspace.next.local'
    $exe = Join-Path $app 'LauncherPlaySpace.exe'
    $origin = Join-Path $app $marker
    $env:PLAYSPACE_NEXT_PROFILE = $null
    [void][IO.Directory]::CreateDirectory($folder)
    if ($Scenario -ne 'fresh') {[void][IO.Directory]::CreateDirectory($app)}
    if ($Scenario -in @('previous', 'upgrade')) {
        Copy-Item -LiteralPath $PreviousExe -Destination $exe
    }
    if ($Scenario -in @('profile', 'upgrade', 'unknown-profile')) {
        [void][IO.Directory]::CreateDirectory($profile)
    }
    if ($Scenario -in @('profile', 'upgrade')) {
        [IO.File]::WriteAllText((Join-Path $profile 'games.json'), '[]')
    }
    switch ($Scenario) {
        'downgrade' {
            [IO.File]::WriteAllText((Join-Path $work 'Newer.cs'), $probe.Replace('2.4.1.0','2.4.2.0'))
            & (Join-Path $env:SystemRoot 'Microsoft.NET\Framework64\v4.0.30319\csc.exe') '/nologo' '/target:winexe' "/out:$exe" (Join-Path $work 'Newer.cs')
            if ($LASTEXITCODE) {throw 'Could not compile downgrade fixture.'}
            [IO.File]::WriteAllText($origin, 'existing:2.4.2')
            $before = (Get-FileHash -LiteralPath $exe).Hash
        }
        'uninstaller' { [IO.File]::WriteAllText((Join-Path $app 'unins001.exe'), 'fixture') }
        'override' { $env:PLAYSPACE_NEXT_PROFILE = $profile }
        'occupied' { [IO.File]::WriteAllText((Join-Path $app 'unrelated.txt'), 'keep') }
        'foreign' { [IO.File]::WriteAllText($origin, 'user file') }
        'stale' { [IO.File]::WriteAllText($origin, 'new:2.4.0') }
        'legacy' {
            $legacy = Join-Path $folder 'profile\GameLauncherPRO'
            [void][IO.Directory]::CreateDirectory($legacy)
            [IO.File]::WriteAllText((Join-Path $legacy 'games.json'), '[]')
        }
    }
    $silent = @('/VERYSILENT','/SUPPRESSMSGBOXES','/SP-','/NORESTART','/NOCLOSEAPPLICATIONS','/NORESTARTAPPLICATIONS')
    $arguments = $silent + @(('/DIR="' + $app + '"'), ('/LOG="' + (Join-Path $folder "$Scenario.log") + '"'))
    if ($Scenario -in @('upgrade', 'flag')) { $arguments += '/PLAYSPACERESTART=1' }
    $test = Start-Process -FilePath (Join-Path $work 'OriginProbe.exe') -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru
    if ($Scenario -eq 'downgrade') {
        if ($test.ExitCode -ne 7 -or (Get-FileHash -LiteralPath $exe).Hash -ne $before) {
            throw 'Downgrade did not stop in PrepareToInstall.'
        }
        Assert-Marker $origin $Expected
        $results.Add([PSCustomObject]@{scenario=$Scenario; marker=$Expected; pass=$true})
        Write-Output 'downgrade correctly rejected'
        return
    }
    if ($test.ExitCode -ne 0 -or (Get-FileHash -LiteralPath $exe).Hash -ne $fixtureHash) {
        throw "$Scenario failed, inspect $folder"
    }
    Assert-Marker $origin $Expected
    if ($Scenario -in @('upgrade', 'flag')) { Assert-Marker (Join-Path $app 'restart-witness.txt') $Expected }
    if ($Scenario -in @('profile', 'upgrade')) { Assert-Marker (Join-Path $profile 'games.json') '[]' }
    if ($Scenario -eq 'occupied') { Assert-Marker (Join-Path $app 'unrelated.txt') 'keep' }
    if ($Scenario -in @('upgrade','foreign')) {
        $uninstaller = Join-Path $app 'unins000.exe'
        $test = Start-Process -FilePath $uninstaller -ArgumentList $silent -WindowStyle Hidden -Wait -PassThru
        if ($test.ExitCode -ne 0 -or (Test-Path -LiteralPath $exe)) { throw 'Fixture uninstall failed.' }
        if ($Scenario -eq 'foreign') { Assert-Marker $origin 'user file' }
        if ($Scenario -eq 'upgrade') {
            if (Test-Path -LiteralPath $origin) { throw 'Owned marker remained after uninstall.' }
            Assert-Marker (Join-Path $profile 'games.json') '[]'
        }
    }
    $results.Add([PSCustomObject]@{scenario=$Scenario; marker=$Expected; pass=$true})
    Write-Output "$Scenario OK"
}

$originalProfile = $env:PLAYSPACE_NEXT_PROFILE
try {
    Test-OriginCase fresh 'new:2.4.1'
    Test-OriginCase fresh 'existing:2.4.1' reinstall
    Test-OriginCase empty 'new:2.4.1'
    foreach ($case in @('previous','upgrade','flag','profile','uninstaller','legacy')) {
        Test-OriginCase $case 'existing:2.4.1'
    }
    foreach ($case in @('override','unknown-profile','occupied','stale')) {
        Test-OriginCase $case 'unknown:2.4.1'
    }
    Test-OriginCase foreign 'user file'
    Test-OriginCase downgrade 'existing:2.4.2'
} finally {
    $env:PLAYSPACE_NEXT_PROFILE = $originalProfile
}
[PSCustomObject]@{
    checked_utc = [DateTime]::UtcNow.ToString('o')
    scope = 'Original 2.4.0 file replaced only in a fixture. Synthetic 2.4.1 PE. No real launcher runs or registrations.'
    compiler = (Get-Content -LiteralPath (Join-Path $work 'compile-production.log') |
        Where-Object { $_ -like 'Compiler engine version:*' } | Select-Object -First 1) -replace '^Compiler engine version: ', ''
    template_sha256 = (Get-FileHash -LiteralPath $source).Hash
    baseline_sha256 = (Get-FileHash -LiteralPath $PreviousExe).Hash
    production_compile_only = $true
    smoke_compile_only = $true
    checks = $results
} | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $work 'results.json') -Encoding UTF8
Write-Output "Results saved in $work"
