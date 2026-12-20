const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {execFileSync, spawn, spawnSync} = require('node:child_process');
const net = require('node:net');
const {performance} = require('node:perf_hooks');
const os = require('node:os');

const root = path.resolve(__dirname, '../..');
const output = process.env.PLAYSPACE_PERF_OUTPUT || path.join(root, 'PlaySpaceNext/test-results');
fs.mkdirSync(output, {recursive: true});
const area = fs.mkdtempSync(path.join(output, 'performance-real-'));
const profile = path.join(area, 'profile');
const provider = process.env.PLAYSPACE_PRESENTMON;
const exe = process.env.PLAYSPACE_NEXT_EXE || path.join(root, 'PlaySpaceNext/src-tauri/target/release/playspace-next.exe');
const fixture = process.env.PLAYSPACE_D3D_FIXTURE || path.join(output, 'performance-fixture/PlaySpace.PerformanceFixture.exe');
const d3dDir = path.join(area, 'd3d');
const d3d = path.join(d3dDir, 'PlaySpaceFixture-Win64-Shipping.exe');
const mockAppData = path.join(area, 'fixture-appdata');
const configFile = path.join(mockAppData, 'PlaySpaceFixture/Saved/Config/Windows/GameUserSettings.ini');
const ini = '[/Script/Engine.GameUserSettings]\r\nResolutionSizeX=1920\r\nResolutionSizeY=1080\r\nFullscreenMode=1\r\nFrameRateLimit=60\r\nFixtureUnknownKey=preserve\r\n';
const brokenDir = path.join(area, 'game-path');
const goodId = '14'.repeat(16);
const badId = '24'.repeat(16);
let pw;
try { pw = require('playwright-core'); }
catch { pw = require(process.env.PLAYSPACE_PLAYWRIGHT_PACKAGE || path.join(process.env.USERPROFILE, '.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright')); }

function write(file, value) { fs.writeFileSync(file, JSON.stringify(value, null, 2)); }
function sleep(ms) { return new Promise(resolve => setTimeout(resolve, ms)); }
async function waitFor(name, check, seconds = 22) {
  const end = performance.now() + seconds * 1000;
  let last;
  while (performance.now() < end) {
    last = await check();
    if (last) return last;
    await sleep(350);
  }
  throw Error('Timed out while waiting for ' + name);
}
async function availablePort() {
  const server = net.createServer();
  await new Promise((resolve, reject) => server.once('error', reject).listen(0, '127.0.0.1', resolve));
  const port = server.address().port;
  await new Promise(resolve => server.close(resolve));
  return port;
}

async function start() {
  const port = await availablePort();
  const child = spawn(exe, [], {
    cwd: root, windowsHide: true, stdio: 'ignore',
    env: {...process.env, PLAYSPACE_NEXT_PROFILE: profile, LOCALAPPDATA: mockAppData,
      WEBVIEW2_USER_DATA_FOLDER: path.join(area, 'webview'),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=' + port + ' --remote-debugging-address=127.0.0.1'},
  });
  const errors = [];
  child.on('error', error => errors.push(error.message));
  let browser;
  try {
    browser = await waitFor('WebView2', async () => {
      if (child.exitCode != null || errors.length) throw Error('Launcher exit ' + child.exitCode + ' ' + errors.join(', '));
      try { return await pw.chromium.connectOverCDP('http://127.0.0.1:' + port, {timeout: 1000}); }
      catch { return null; }
    }, 40);
    const context = browser.contexts()[0];
    const page = context.pages()[0] || await context.waitForEvent('page', {timeout: 10000});
    page.on('pageerror', error => errors.push(error.message));
    await require('./decline-analytics.cjs')(page);
    const invoke = (operation, payload) => page.evaluate(
      ([operation, payload]) => window.__TAURI_INTERNALS__.invoke('request', {operation, payload}), [operation, payload]);
    return {child, browser, page, errors, invoke,
      perf: (action, data = {}) => invoke('performance', {action, ...data}),
      doc: (action, data = {}) => invoke('doctor', {action, ...data})};
  } catch (error) {
    if (browser) await browser.close().catch(() => {});
    child.kill();
    throw error;
  }
}
async function stop(runtime) {
  if (!runtime) return;
  await runtime.browser.close().catch(() => {});
  if (runtime.child.exitCode == null) {
    runtime.child.kill();
    await new Promise(resolve => {
      runtime.child.once('exit', resolve);
      setTimeout(resolve, 1300);
    });
  }
}
function processTreeUsage(pid) {
  const script = "$ErrorActionPreference='Stop'\n$root=[int]$env:PLAYSPACE_TEST_ROOT_PID\n$tree=@(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId)\n$ids=[Collections.Generic.HashSet[int]]::new()\n[void]$ids.Add($root)\nfor($i=0;$i -lt 8;$i++){\n  $count=$ids.Count\n  foreach($row in $tree){if($ids.Contains([int]$row.ParentProcessId)){[void]$ids.Add([int]$row.ProcessId)}}\n  if($ids.Count -eq $count){break}\n}\n$result=@(Get-Process -Id @($ids) -ErrorAction SilentlyContinue | ForEach-Object {\n  [pscustomobject]@{pid=$_.Id;cpu=[double]$_.CPU;privateBytes=$_.PrivateMemorySize64}\n})\nConvertTo-Json -InputObject $result -Compress";
  const powershell = path.join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe');
  const raw = execFileSync(powershell, ['-NoProfile', '-NonInteractive', '-Command', script], {
    windowsHide: true, encoding: 'utf8', env: {...process.env, PLAYSPACE_TEST_ROOT_PID: String(pid)}, timeout: 8000,
  });
  return JSON.parse(raw);
}
async function cost(pid, seconds) {
  const start = processTreeUsage(pid);
  const started = performance.now();
  await sleep(seconds * 1000);
  const end = processTreeUsage(pid);
  const elapsed = (performance.now() - started) / 1000;
  let cpu = 0;
  let mem = 0;
  for (const process of end) {
    mem += process.privateBytes;
    const before = start.find(p => p.pid === process.pid);
    if (before) cpu += Math.max(0, process.cpu - before.cpu);
  }
  return {elapsed, cpuOneCorePercent: cpu / elapsed * 100,
    cpuMachinePercent: cpu / elapsed * 100 / os.cpus().length, privateBytes: mem, processes: end.length};
}
function launcherWindowVisible(page) {
  return page.evaluate(() => window.__TAURI_INTERNALS__.invoke('plugin:window|is_visible', {label: 'main'}));
}
function traceVisible(name) {
  const tool = path.join(process.env.SystemRoot, 'System32/logman.exe');
  const result = spawnSync(tool, ['query', name, '-ets'], {windowsHide: true, stdio: 'ignore', timeout: 5000});
  return result.status === 0;
}
function button(page, name) { return page.getByRole('button', {name, exact: true}); }

(async () => {
  let runtime;
  try {
    for (const dir of [d3dDir, brokenDir, profile, path.join(profile, 'posters')]) fs.mkdirSync(dir, {recursive: true});
    fs.copyFileSync(fixture, d3d);
    fs.mkdirSync(path.dirname(configFile), {recursive: true});
    fs.writeFileSync(configFile, ini);
    fs.writeFileSync(path.join(profile, 'posters/proof.png'), 'owned disposable cache fixture');
    const absentExe = path.join(brokenDir, 'missing.exe');
    fs.writeFileSync(absentExe, 'temporary existing game path');
    const games = [
      {Name: 'PlaySpace D3D fixture', ExePath: d3d, InstallDirectory: d3dDir, LibraryId: goodId, PlayedSeconds: 0},
      {Name: 'Missing EXE fixture', ExePath: path.join(brokenDir, 'missing.exe'), InstallDirectory: brokenDir,
        LibraryId: badId, PlayedSeconds: 0},
    ];
    write(path.join(profile, 'games.json'), games);
    write(path.join(profile, 'preferences.json'), {Language: 'ru', OfflineMode: true, CloseBehavior: 2, SeasonalTheme: 'winter'});
    runtime = await start();
    const {page, invoke, perf, doc} = runtime;
    await button(page.locator('.sidebar nav'), 'Производительность').click();
    await page.getByRole('heading', {name: 'Производительность', exact: true}).waitFor();
    await waitFor('real CPU samples', async () => (await perf('live', {range: 60, visible: true})).latest?.cpu != null);
    const inventory = await perf('inventory');
    assert(inventory.hardware.cpu && inventory.hardware.logicalCores > 0 && inventory.hardware.ramBytes > 0);
    assert(inventory.hardware.gpus.some(gpu => gpu.name && gpu.device !== 0));
    const live = await waitFor('real chart samples', async () => {
      const current = await perf('live', {range: 60, visible: true});
      return current.points.filter(p => p.cpu !== null).length > 2 && current;
    });
    await page.locator('.chart-line').first().waitFor();
    await page.screenshot({path: path.join(area, 'performance-live-ru.png')});
    await page.locator('.diag-chart').first().scrollIntoViewIfNeeded();
    await page.screenshot({path: path.join(area, 'performance-charts-ru.png')});
    const hardwareSection = page.getByRole('heading', {name: 'Оборудование', exact: true}).locator('../..');
    await hardwareSection.screenshot({path: path.join(area, 'hardware-ru.png')});
    await page.locator('.page-heading').scrollIntoViewIfNeeded();
    const cdp = await page.context().newCDPSession(page);
    const viewportChecks = [];
    for (const [width, height, scale] of [[900, 640, 1], [1280, 720, 1.25], [1366, 768, 1.5], [1920, 1080, 1], [2560, 1440, 2]]) {
      await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: scale, mobile: false});
      await waitFor('responsive viewport', async () => (await page.evaluate(() => innerWidth)) === width);
      const measured = await page.evaluate(() => ({width: innerWidth, height: innerHeight,
        scroll: document.documentElement.scrollWidth, dpr: devicePixelRatio}));
      assert(measured.scroll <= measured.width + 2, 'Unexpected horizontal overflow at ' + width);
      viewportChecks.push(measured);
      if (width === 900) await page.screenshot({path: path.join(area, 'performance-live-900.png')});
    }
    await cdp.send('Emulation.clearDeviceMetricsOverride');

    await button(page.locator('.sidebar nav'), 'Doctor').click();
    const scanUi = page.getByRole('region', {name: 'PlaySpace Doctor'});
    await scanUi.getByRole('combobox').selectOption(badId);
    fs.unlinkSync(absentExe);
    await button(page, 'Быстрая проверка').click();
    let report = await waitFor('completed quick diagnosis', async () => {
      const result = await doc('status');
      return result?.state === 'completed' && result;
    });
    assert(report.findings.some(f => f.key === 'executableMissing' && f.status === 'problem'));
    await page.getByText('Исполняемый файл игры отсутствует', {exact: true}).first().waitFor();
    await page.screenshot({path: path.join(area, 'doctor-problem-ru.png')});
    await button(page, 'Экспорт отчёта').click();
    await page.getByRole('region', {name: 'Предпросмотр экспорта', exact: true}).waitFor();
    const doctorReport = path.join(area, 'doctor.json');
    await doc('export', {report: report.id, path: doctorReport, confirmed: true});
    const exported = fs.readFileSync(doctorReport, 'utf8');
    assert(!exported.includes('gameId') && !exported.includes('missing.exe') && !exported.includes('Missing EXE'));
    await button(page, 'Закрыть').click();

    await button(page, 'Очистить кеш обложек').click();
    await button(page, 'Подтвердить исправление').waitFor();
    assert(fs.existsSync(path.join(profile, 'posters/proof.png')));
    await button(page, 'Подтвердить исправление').click();
    await waitFor('cleared owned cache', () => !fs.existsSync(path.join(profile, 'posters/proof.png')));

    const full = await doc('start', {mode: 'full'});
    const fullReport = await waitFor('completed full diagnosis', async () => {
      const result = await doc('status', {report: full.id});
      return result.state !== 'running' && result;
    }, 33);
    assert.equal(fullReport.state, 'completed');
    assert(fullReport.findings.some(f => f.source === 'storageCim'));
    const cancellable = await doc('start', {mode: 'full'});
    await doc('cancel', {report: cancellable.id});
    const cancelled = await waitFor('cancelled diagnosis', async () => {
      const result = await doc('status', {report: cancellable.id});
      return result.state !== 'running' && result;
    });
    assert.equal(cancelled.state, 'cancelled');

    const before = await perf('settings');
    assert.equal(before.settings.recordSessions, false);
    await assert.rejects(() => perf('providerInstall', {path: d3d}), /providerRejected/);
    if (provider) {
      const connected = await perf('providerInstall', {path: path.resolve(provider)});
      assert.equal(connected.provider, 'providerInstalled');
    }
    const option = {...before.settings, recordSessions: true, fps: Boolean(provider), sensorSeconds: 1, graphSeconds: 1};
    await perf('configure', {settings: option});
    const checkVisibility = process.env.PLAYSPACE_TEST_VISIBILITY === '1';
    if (checkVisibility) {
      await invoke('workspace', {area: 'settings', action: 'save', value: {HideWhilePlaying: true, RestoreAfterPlaying: true}});
    }

    await button(page, 'Библиотека').click();
    await button(page, 'PlaySpace D3D fixture').click();
    await button(page, 'Играть').click();
    const active = await waitFor('confirmed game process', async () =>
      (await perf('activity')).active.find(a => a.gameId === goodId && a.state === 'recording'));
    if (provider) {
      await waitFor('live FPS from ETW', async () => (await perf('activity')).active.find(a => a.id === active.id && a.fps > 0), 18);
    }
    if (checkVisibility) await waitFor('launcher window hidden during game', async () => !(await launcherWindowVisible(page)));
    const automatic = await waitFor('saved automatic session', async () => {
      const list = await perf('sessions', {id: goodId});
      return list.sessions.find(s => s.id === active.id && s.status === 'completed');
    }, 35);
    assert(automatic.totals.samples > 5);
    if (provider) assert(automatic.frame && automatic.frame.count > 150 && automatic.frame.averageFps > 15);
    if (checkVisibility) {
      await waitFor('launcher window restored after game exits', () => launcherWindowVisible(page));
      await invoke('workspace', {area: 'settings', action: 'save', value: {HideWhilePlaying: false}});
    }

    await button(page.locator('.sidebar nav'), 'Производительность').click();
    await button(page, 'Бенчмарк').click();
    await page.getByRole('region', {name: 'PlaySpace Performance'}).getByRole('combobox').first().selectOption(goodId);
    await page.getByLabel('Длительность, с', {exact: true}).fill('10');
    await page.getByLabel('Прогрев, с', {exact: true}).fill('1');
    await page.getByLabel('Игровая сцена', {exact: true}).fill('Fixture scene');
    await waitFor('game launch guard release', async () => {
      const current = await invoke('runtime', {});
      return !current.sessions.some(session => session.id === goodId);
    });
    await button(page, 'Запустить бенчмарк').click();
    await waitFor('benchmark start', async () => (await perf('activity')).active.find(a => a.gameId === goodId && a.kind === 'benchmark'), 12);
    const benchmark = await waitFor('saved benchmark', async () => {
      const list = await perf('sessions', {id: goodId});
      return list.sessions.find(s => s.kind === 'benchmark' && s.status === 'completed');
    }, 25);
    assert(benchmark.seconds >= 10 && benchmark.seconds <= 12 && benchmark.totals.samples > 4);
    if (provider) assert(benchmark.frame && benchmark.frame.count > 75 && benchmark.frame.averageFps > 15);

    await button(page, 'История').click();
    await page.locator('.diag-compare-controls').waitFor();
    await page.screenshot({path: path.join(area, 'history-ru.png')});
    await page.locator('.diag-compare-controls select').nth(0).selectOption(automatic.id);
    await page.locator('.diag-compare-controls select').nth(1).selectOption(benchmark.id);
    await button(page, 'Сравнить').click();
    await page.getByRole('heading', {name: 'Сравнение сессий', exact: true}).scrollIntoViewIfNeeded();
    await page.screenshot({path: path.join(area, 'session-compare-ru.png')});
    const comparison = await perf('compare', {a: automatic.id, b: benchmark.id});
    if (provider) assert.equal(comparison.fps.difference, comparison.fps.b - comparison.fps.a);
    const sessionExport = path.join(area, 'benchmark.csv');
    await perf('sessionExport', {session: benchmark.id, path: sessionExport, format: 'csv', confirmed: true});
    assert(fs.readFileSync(sessionExport, 'utf8').includes('average_fps'));
    await assert.rejects(() => perf('sessionExport',
      {session: benchmark.id, path: sessionExport, format: 'csv', confirmed: true}), /Choose a new file name/);

    await page.locator('.language-switch').selectOption('en');
    await page.getByRole('heading', {name: 'Session comparison', exact: true}).waitFor();
    await button(page.locator('.sidebar nav'), 'Doctor').click();
    await page.getByRole('heading', {name: 'PlaySpace Doctor', exact: true}).waitFor();
    await button(page, 'Quick scan').waitFor();
    await page.screenshot({path: path.join(area, 'doctor-en.png')});
    assert.equal(runtime.errors.length, 0, runtime.errors.join('\n'));
    const legacy = await invoke('workspace', {area: 'settings', action: 'get'});
    assert(legacy.OfflineMode && legacy.SeasonalTheme === 'winter');
    await waitFor('prior game exit', async () => !(await invoke('runtime', {})).sessions.some(session => session.id === goodId), 22);
    const intent = {id: goodId, preset: 'stable30'};
    const changes = await invoke('graphics', {action: 'preset_plan', ...intent});
    assert(changes.changes.some(change => change.setting === 'FrameRateLimit' && change.after === '30'));
    await assert.rejects(() => invoke('graphics', {action: 'preset_apply', ...intent, review: changes.review}));
    await invoke('graphics', {action: 'preset_apply', ...intent, review: changes.review, confirmed: true});
    assert(fs.readFileSync(configFile, 'utf8').includes('FrameRateLimit=30'));
    assert(fs.readFileSync(configFile, 'utf8').includes('FixtureUnknownKey=preserve'));
    const rollback = await invoke('graphics', {id: goodId, action: 'preset_undo_plan'});
    await invoke('graphics', {id: goodId, action: 'preset_undo', review: rollback.review, confirmed: true});
    assert.equal(fs.readFileSync(configFile, 'utf8'), ini);

    if (process.env.PLAYSPACE_TEST_PACKAGED === '1') {
      assert.equal((await doc('availableActions')).webviewInstaller, true);
      const installPreview = await doc('fixPrepare', {fix: 'webviewInstaller'});
      assert.equal(installPreview.change.publisher, 'Microsoft Corporation');
      await assert.rejects(() => doc('fixApply', {review: installPreview.review}), /confirm/);
    }

    let interrupted, traced;
    if (process.env.PLAYSPACE_TEST_RECOVERY === '1') {
      await perf('benchmark', {id: goodId, seconds: 600, warmup: 0, scene: 'Recovery fixture'});
      interrupted = await waitFor('committed crash checkpoint', async () => {
        const a = (await perf('activity')).active.find(a => a.kind === 'benchmark' && a.state === 'recording');
        return a && fs.existsSync(path.join(profile, 'performance/sessions', a.id + '.json')) && a.id;
      });
      if (provider) {
        await waitFor('live frames before interruption', async () => (await perf('activity')).active.some(a => a.id === interrupted && a.fps > 0));
        const activeFile = fs.readdirSync(path.join(profile, 'performance/traces')).find(file => /^[0-9a-f]{32}\.trace$/.test(file));
        assert(activeFile);
        const name = 'PlaySpace-' + activeFile.slice(0, -6);
        if (traceVisible(name)) traced = name;
      }
      const exited = new Promise(resolve => runtime.child.once('exit', resolve));
      runtime.child.kill();
      await exited;
    }
    await stop(runtime);
    runtime = undefined;
    runtime = await start();
    await button(runtime.page, 'Performance').waitFor();
    const restart = await runtime.perf('sessions', {id: goodId});
    assert(restart.sessions.some(s => s.id === benchmark.id));
    assert(restart.sessions.some(s => s.id === automatic.id));
    if (interrupted) {
      assert(restart.sessions.some(s => s.id === interrupted && s.status === 'interrupted'));
      const markers = path.join(profile, 'performance/traces');
      await waitFor('stale trace marker cleanup', () => !fs.existsSync(markers) || !fs.readdirSync(markers).some(file => file.endsWith('.trace')));
      if (traced) await waitFor('stopped ETW session', () => !traceVisible(traced), 6);
    }
    assert.equal((await runtime.perf('settings')).settings.recordSessions, true);
    assert((await runtime.doc('history')).reports.some(r => r.id === report.id));
    let usage;
    if (process.env.PLAYSPACE_TEST_USAGE === '1') {
      await runtime.invoke('window_action', {action: 'hide'});
      await sleep(5000);
      const idle = await cost(runtime.child.pid, 15);
      await runtime.invoke('window_action', {action: 'show'});
      await button(runtime.page.locator('.sidebar nav'), 'Performance').click();
      await waitFor('live monitoring after restart', async () => (await runtime.perf('live', {range: 60, visible: true})).latest?.cpu != null);
      const liveCost = await cost(runtime.child.pid, 15);
      usage = {idle, live: liveCost};
    }
    const environment = {usage, interrupted: Boolean(interrupted), etwRecoveryVerified: Boolean(traced), hideWhilePlayingVerified: checkVisibility, hardware: inventory.hardware, volumes: inventory.volumes,
      live: live.latest, viewportChecks, diagnosis: fullReport.findings.map(f => ({key: f.key, status: f.status})),
      automatic, benchmark, published: false};
    write(path.join(area, 'evidence.json'), environment);
    console.log('PASS Windows WebView2 Performance and Doctor. Evidence: ' + area);
  } catch (error) {
    if (runtime) {
      await runtime.page.screenshot({path: path.join(area, 'failure.png')}).catch(() => {});
      console.error(JSON.stringify({profile: area, error: String(error), page: await runtime.page.locator('body').innerText().then(s => s.slice(0, 2100)).catch(() => '')}));
    }
    throw error;
  } finally { await stop(runtime); }
})().catch(error => { console.error(error); process.exitCode = 1; });
