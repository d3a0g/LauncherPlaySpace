// Optional isolated upgrade stage for analytics-desktop.cjs. Unlike the marker
// unit fixture, this stage installs the actual Tauri candidate into a scratch
// folder. Keep the Inno callbacks, omit integrations and automatic launch.
const fs=require('node:fs');
const path=require('node:path');
const assert=require('node:assert/strict');
const {randomUUID,createHash}=require('node:crypto');
const {execFileSync}=require('node:child_process');

module.exports=function install(iscc,area,candidate) {
  const parent=fs.realpathSync(path.resolve(__dirname,'../test-results'));
  assert.equal(path.dirname(fs.realpathSync(area)),parent);
  assert(/^analytics-upgrade-[a-zA-Z0-9]+$/.test(path.basename(area)));
  const app=path.join(area,'app');
  assert.equal(fs.realpathSync(app),path.join(fs.realpathSync(area),'app'));
  const client=path.join(app,'LauncherPlaySpace.exe');
  const template=fs.readFileSync(path.resolve(__dirname,'../../installer/PlaySpace2.iss'),'utf8');
  const id='PlaySpace.UpgradeTest.'+randomUUID();
  const code=template.match(/^const\r?\n  WebViewClient[\s\S]+/m)?.[0]
    .replaceAll('{localappdata}', '{app}\\..\\profile')
    .replaceAll('LauncherPlaySpace.PlaySpace2.LocalSmoke_is1',id)
    .replaceAll('if not WebViewInstalled then', 'if False then');
  assert(code?.includes('function DetectInstallOrigin: String;') && code.includes(id));
  assert(!/^\[|if not WebViewInstalled then|\{localappdata\}/im.test(code));
  // No registry entries, uninstall data, integration, or external bootstraps.
  const source=[
    '#define SmokeTest',
    '#define AppVersion "2.4.1"',
    '#define AppExe "LauncherPlaySpace.exe"',
    '[Setup]',
    'AppId='+id,
    'AppName=PlaySpace isolated upgrade test',
    'AppVersion={#AppVersion}',
    'DefaultDirName='+app,
    'PrivilegesRequired=lowest',
    'ArchitecturesAllowed=x64compatible',
    'ArchitecturesInstallIn64BitMode=x64compatible',
    'CreateUninstallRegKey=no',
    'Uninstallable=no',
    'CloseApplications=no',
    'RestartApplications=no',
    'UsePreviousAppDir=no',
    'UsePreviousTasks=no',
    'OutputDir='+area,
    'OutputBaseFilename=UpgradeTest',
    'Compression=none',
    '[Files]',
    'Source: "{#Candidate}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion',
    '[Code]',
    'procedure UpdateInstallerProgress(Current, Maximum: Integer); begin end;',
    code
  ].join('\r\n');
  const iss=path.join(area,'UpgradeTest.iss');
  const setup=path.join(area,'UpgradeTest.exe');
  fs.writeFileSync(iss,'\uFEFF'+source,{flag:'wx'});
  const opts={cwd:area,windowsHide:true,timeout:60000};
  const digest=file=>createHash('sha256').update(fs.readFileSync(file)).digest('hex');
  try {
    execFileSync(path.resolve(iscc),['/DCandidate='+path.resolve(candidate),iss],opts);
    execFileSync(setup,['/VERYSILENT','/SUPPRESSMSGBOXES','/SP-','/NORESTART','/NOCLOSEAPPLICATIONS',
      '/NORESTARTAPPLICATIONS','/DIR='+app],opts);
    assert.equal(digest(client),digest(candidate));
    assert.equal(fs.readFileSync(path.join(app,'playspace-install-origin.txt'),'ascii'),'existing:2.4.1');
  } finally {
    if(fs.existsSync(setup)) fs.unlinkSync(setup);
  }
};
