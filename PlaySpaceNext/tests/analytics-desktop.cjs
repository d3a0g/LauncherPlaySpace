// Windows smoke test. Both executables run as disposable copies with one isolated
// profile. Optional ISCC builds a private, unregistered test installer.
// No live profile, server or signed file is edited.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const net = require('node:net');
const {spawn, execFileSync} = require('node:child_process');
const {setTimeout: delay} = require('node:timers/promises');
const pw = require(process.env.PLAYSPACE_PLAYWRIGHT_PACKAGE || 'playwright-core');
const baseline = process.env.PLAYSPACE_BASELINE_EXE;
const candidate = process.env.PLAYSPACE_NEXT_EXE;
const baselineOnly = process.argv.includes('--baseline');
assert(process.platform === 'win32' && baseline && (candidate || baselineOnly),
  'Requires Windows and PLAYSPACE_BASELINE_EXE, plus PLAYSPACE_NEXT_EXE unless --baseline is set.');
const scratch = path.resolve(__dirname, '../test-results');
fs.mkdirSync(scratch, {recursive:true});
const area = fs.mkdtempSync(path.join(scratch, 'analytics-upgrade-'));
const output = process.env.PLAYSPACE_TEST_REPORT_DIR || area;
const profile = path.join(area, 'profile', 'io.playspace.next.local');
const app = path.join(area, 'app');
const staged = path.join(app, 'LauncherPlaySpace.exe');
for (const dir of [app, profile, output, path.join(area, 'local'), path.join(area, 'roaming')]) {
  fs.mkdirSync(dir, {recursive:true});
}
const save = (p, value) => fs.writeFileSync(p, JSON.stringify(value, null, 2));
const read = file => JSON.parse(fs.readFileSync(path.join(profile, file), 'utf8'));
const fixture = path.join(area, 'fixture.exe');
const title = 'PlaySpace Upgrade Fixture';
fs.writeFileSync(fixture, 'Not executable. Library metadata fixture only.');
save(path.join(profile, 'games.json'), [{Name:title, IsPinned:true, PlayedSeconds:7712, ExePath:fixture,
  LibraryId:'ba'.repeat(16), InstallDirectory:area, migrationTestTag:'preserve'}]);
save(path.join(profile, 'preferences.json'), {Language:'ru', OfflineMode:true, CloseBehavior:2,
  SeasonalTheme:'classic', LiveDesignAuto:false, MemeQuotes:false, ReduceMotion:true});
const report = {
  test:'Synthetic profile on Windows, launcher in offline mode, classic library, no games running.',
  measuredAt:new Date().toISOString(),
  binaries:{baselineBytes:fs.statSync(baseline).size, candidateBytes:baselineOnly ? undefined : fs.statSync(candidate).size},
  scope:'CPU and memory are process-tree counters. TCP counts are established non-loopback connections at both endpoints. WebView byte counts are external HTTP responses during the sample. This does not measure native transfer volume, TLS or transport overhead.',
  cases:{}, checks:[]
};

function counters(pid) {
  // Read only parent IDs to discover the test tree. Return aggregate usage and
  // count of external connections, without process names, paths or addresses.
  const script = [
    "$ErrorActionPreference='Stop'",
    '$tree = [Collections.Generic.HashSet[int]]::new()',
    '[void]$tree.Add([int]$env:PLAYSPACE_TEST_ROOT_PID)',
    '$list = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId',
    'for ($n=0; $n -lt 8; $n++) {',
    '  $count=$tree.Count',
    '  foreach ($p in $list) { if ($tree.Contains([int]$p.ParentProcessId)) { [void]$tree.Add([int]$p.ProcessId) } }',
    '  if ($tree.Count -eq $count) { break }',
    '}',
    '$connections = @(Get-NetTCPConnection -OwningProcess @($tree) -State Established -ErrorAction SilentlyContinue |',
    '  Where-Object { $_.RemoteAddress -notmatch "^(127[.]|::1$|::ffff:127[.])" })',
    '$data = @(Get-Process -Id @($tree) -ErrorAction SilentlyContinue | ForEach-Object {',
    '  @{id=$_.Id; cpu=[double]$_.CPU; memory=$_.WorkingSet64; private=$_.PrivateMemorySize64}',
    '})',
    '@{ms=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds(); cores=[Environment]::ProcessorCount; data=$data; tcp=$connections.Count} | ConvertTo-Json -Compress'
  ].join('\n');
  return JSON.parse(execFileSync(path.join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
    ['-NoProfile', '-NonInteractive', '-Command', script], {env:{...process.env, PLAYSPACE_TEST_ROOT_PID:String(pid)},
      encoding:'utf8', windowsHide:true, timeout:30000}));
}
const rounded = n => Number(n.toFixed(3));
async function measure(page, pid) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Network.enable');
  let externalRequests=0, responseBytes=0;
  const external = new Set();
  cdp.on('Network.requestWillBeSent', ({requestId, request}) => {
    const url = new URL(request.url);
    if (/^https?:$/.test(url.protocol) && !/^(?:127\.0\.0\.1|(?:.*\.)?localhost|\[::1\])$/.test(url.hostname)) {
      external.add(requestId);
      externalRequests++;
    }
  });
  cdp.on('Network.loadingFinished', ({requestId, encodedDataLength}) => {
    if (external.has(requestId)) responseBytes+=encodedDataLength;
  });
  await delay(8000);
  const a = counters(pid);
  externalRequests=0;
  responseBytes=0;
  external.clear();
  await delay(12000);
  const b = counters(pid);
  await cdp.detach();
  const secs = (b.ms-a.ms)/1000;
  let cpuSeconds=0, working=0, privateBytes=0;
  for (const p of b.data) {
    const before = a.data.find(x=>x.id===p.id);
    if (before) cpuSeconds += Math.max(0, p.cpu-before.cpu);
    working += p.memory;
    privateBytes += p.private;
  }
  assert(b.data.some(p=>p.id===pid));
  return {elapsedSeconds:secs, processes:b.data.length, logicalCPUs:b.cores,
    cpuMachinePercent:rounded(100*cpuSeconds/secs/b.cores), cpuCorePercent:rounded(100*cpuSeconds/secs),
    workingSetMiB:rounded(working/1048576), privateMiB:rounded(privateBytes/1048576),
    externalTCPEstablished:[a.tcp,b.tcp], webviewExternalRequests:externalRequests, webviewResponseBytes:responseBytes};
}

async function portNumber() {
  const listener=net.createServer();
  await new Promise((ok,fail)=>listener.once('error',fail).listen(0,'127.0.0.1',ok));
  const port=listener.address().port;
  await new Promise(ok=>listener.close(ok));
  return port;
}

async function run(label, version, action) {
  const port = await portNumber();
  const child = spawn(staged, [], {cwd:app, windowsHide:true, stdio:'ignore',
    env:{...process.env, PLAYSPACE_NEXT_PROFILE:profile, LOCALAPPDATA:path.join(area,'local'),
      APPDATA:path.join(area,'roaming'), WEBVIEW2_USER_DATA_FOLDER:path.join(area,'webview'),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-address=127.0.0.1 --remote-debugging-port='+port+
      ' --disable-background-networking --disable-component-update --disable-sync --no-first-run'}});
  let browser,page;
  const errors=[];
  child.on('error',e=>errors.push(e.message));
  try {
    for(let i=0;i<80;i++) {
      if(child.exitCode!==null || errors.length) throw Error('Fixture launch failed '+child.exitCode+' '+errors.join(', '));
      try {browser=await pw.chromium.connectOverCDP('http://127.0.0.1:'+port,{timeout:1000}); break;}
      catch {await delay(400);}
    }
    assert(browser,'WebView2 unavailable');
    const context=browser.contexts()[0];
    page=context.pages()[0] || await context.waitForEvent('page',{timeout:10000});
    page.setDefaultTimeout(25000);
    page.on('pageerror',()=>errors.push('WebView runtime error'));
    const footer=page.locator('.statusbar');
    await footer.waitFor();
    assert((await footer.innerText()).includes('PlaySpace '+version),'Wrong version in footer');
    if (version==='2.4.1' && process.env.PLAYSPACE_EXPECTED_SCRIPT) {
      const src=await page.locator('script[type="module"][src]').first().getAttribute('src');
      assert.equal(path.posix.basename(src),process.env.PLAYSPACE_EXPECTED_SCRIPT,'Embedded UI bundle mismatch');
      report.embeddedScript=path.posix.basename(src);
    }
    await page.getByText(title,{exact:true}).first().waitFor();
    assert.equal(read('preferences.json').OfflineMode,true);
    const status=()=>page.evaluate(()=>window.__TAURI_INTERNALS__.invoke('analytics_status'));
    const shot=name=>page.screenshot({path:path.join(output,name+'.png'),animations:'disabled'});
    await action({page,status,shot,measure:async()=>{
      report.cases[label]=await measure(page,child.pid);
      console.log(label,JSON.stringify(report.cases[label]));
    }});
    assert.deepEqual(errors,[]);
  } finally {
    if(page) await page.evaluate(()=>{void window.__TAURI_INTERNALS__.invoke('request',
      {operation:'window_action',payload:{action:'quit'}});}).catch(()=>{});
    if(browser) await browser.close().catch(()=>{});
    for(let i=0;i<40 && child.exitCode===null;i++) await delay(200);
    if(child.exitCode===null) {child.kill(); throw Error('Fixture did not exit cleanly');}
    assert.equal(child.exitCode,0);
    await delay(500);
  }
  const [game]=read('games.json');
  assert.equal(game.Name,title);
  assert.equal(game.PlayedSeconds,7712);
  assert.equal(game.IsPinned,true);
  assert.equal(game.migrationTestTag,'preserve');
  assert.equal(read('preferences.json').OfflineMode,true);
}

(async()=>{
  fs.copyFileSync(baseline,staged,fs.constants.COPYFILE_EXCL);
  await run('baseline-2.4.0','2.4.0',async({measure})=>{await measure();});
  report.checks.push('Baseline launches offline and preserves the synthetic game, play time, pinned flag and a custom field.');
  save(path.join(output,'baseline.json'),report);
  if (baselineOnly) return;
  if (process.env.PLAYSPACE_TEST_ISCC) {
    require('./analytics-installer.cjs')(process.env.PLAYSPACE_TEST_ISCC,area,candidate);
    report.checks.push('Inno Setup copied the 2.4.1 client over 2.4.0 and set existing:2.4.1. No registration, shortcuts, WebView bootstrap or auto-restart. Manual launch after setup.');
  } else {
    fs.copyFileSync(candidate,staged);
    report.checks.push('Portable binary replacement, without running an installer.');
  }
  let id,queued;
  await run('opt-out-2.4.1','2.4.1',async({page,status,shot,measure})=>{
    const modal=page.locator('.privacy-dialog');
    await modal.getByText('Помогите сделать PlaySpace лучше',{exact:true}).waitFor();
    const first=await status();
    assert.equal(first.enabled,false);
    assert.equal(first.decided,false);
    assert.equal(first.queued,0);
    assert.equal(first.installationId,null);
    assert.equal(first.errors,false);
    assert.equal(first.configured,false,'This test requires a build with no collection server');
    await shot('native-consent-ru');
    await require('./decline-analytics.cjs')(page);
    const declined=await status();
    assert(declined.decided && !declined.enabled && !declined.queued && !declined.installationId);
    await measure();
    report.checks.push('Existing 2.4.0 profile opens in 2.4.1. No ID or events before consent or after decline.');
    await page.getByRole('button',{name:'Открыть настройки',exact:true}).click();
    await page.getByRole('button',{name:'Конфиденциальность',exact:true}).click();
    const usage=page.getByRole('checkbox',{name:/Статистика использования/});
    await usage.waitFor();
    await shot('native-privacy-off-ru');
    await usage.click();
    await page.getByText('Выбор сохранён.',{exact:true}).waitFor();
    const enabled=await status();
    assert(enabled.enabled && !enabled.errors && enabled.queued>0);
    id=enabled.installationId; queued=enabled.queued;
    assert(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i.test(id));
  });
  await run('opt-in-2.4.1','2.4.1',async({page,status,measure})=>{
    const initial=await status();
    assert(initial.enabled && !initial.errors && initial.installationId===id && initial.queued>queued);
    assert.equal(await page.locator('.privacy-dialog').count(),0);
    await measure();
    const invoke=(cmd,args)=>page.evaluate(([cmd,args])=>window.__TAURI_INTERNALS__.invoke(cmd,args),[cmd,args]);
    const before=(await status()).queued;
    await assert.rejects(invoke('analytics_track',{event:'unknown_test_name'}));
    await invoke('analytics_track',{event:'application_error'});
    assert.equal((await status()).queued,before);
    const cleared=await invoke('analytics_clear_queue');
    assert.equal(cleared.queued,0);
    const next=await invoke('analytics_reset_id');
    assert(next.installationId && next.installationId!==id);
    const off=await invoke('analytics_consent',{enabled:false,errors:false});
    assert(!off.enabled && !off.errors && !off.queued);
    await assert.rejects(invoke('analytics_delete_data'),/analytics_not_configured/);
    const retry=await status();
    assert(!retry.enabled && !retry.queued && retry.installationId===next.installationId);
    report.checks.push('Consent, stable UUIDv4 and offline queue survive restart. Clear, reset and revocation succeed.');
    report.checks.push('The native boundary rejects unknown event names, ignores diagnostics without consent and preserves deletion credentials on an unavailable endpoint.');
  });
  save(path.join(output,'results.json'),report);
})().catch(err=>{console.error(err); process.exitCode=1;}).finally(()=>{
  if (fs.existsSync(staged)) fs.unlinkSync(staged);
});
