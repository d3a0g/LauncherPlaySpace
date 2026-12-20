// Real Tauri/WebView2 smoke, screenshots and measurements with a temporary local profile.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {spawn, execFileSync} = require('node:child_process');
const {setTimeout: delay} = require('node:timers/promises');
let playwright;
try { playwright = require('playwright-core'); }
catch {
  playwright = require(process.env.PLAYSPACE_PLAYWRIGHT_PACKAGE ??
    path.join(process.env.USERPROFILE, '.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright'));
}
const project = path.resolve(__dirname, '..');
const root = path.dirname(project);
const baseline = process.argv.includes('--baseline');
const windows = process.argv.includes('--windows');
const label = baseline ? 'baseline' : windows ? 'redesign-window' : 'redesign';
const measures = process.argv.includes('--measure');
const results = path.join(project, 'test-results');
fs.mkdirSync(results,{recursive:true});
const output = fs.mkdtempSync(path.join(results, label + '-'));
const resultRoot = path.resolve(process.env.PLAYSPACE_TEST_REPORT_DIR ?? path.join(results, 'redesign-report'));
const screens = path.join(resultRoot, 'screenshots');
fs.mkdirSync(screens, {recursive:true});

const fixture = process.env.PLAYSPACE_TEST_ARTWORK ?? path.join(root, '..', 'public-artwork');
const profile = path.join(output, 'profile');
const sampleGames = [
  ['1091500', 'Cyberpunk 2077'], ['620', 'Portal 2'], ['892970', 'Valheim'],
  ['548430', 'Deep Rock Galactic'], ['413150', 'Stardew Valley'], ['105600', 'Terraria'],
  ['264710', 'Subnautica'], ['394360', 'Hearts of Iron IV'], ['427520', 'Factorio'],
  ['1172470', 'Apex Legends'], ['1966720', 'Lethal Company'], ['440', 'Team Fortress 2']
];
for (const dir of ['posters', 'hero-posters', 'wide-posters','custom-artwork']) fs.mkdirSync(path.join(profile, dir), {recursive:true});
const games = sampleGames.map(([id, name], i) => {
  for (const [suffix, dir] of [['', 'posters'], ['-hero', 'hero-posters'], ['-header', 'wide-posters']]) {
    const file = path.join(fixture, id + suffix + '.jpg');
    if (fs.existsSync(file)) fs.copyFileSync(file, path.join(profile, dir, id + '.jpg'));
  }
  const install = path.join(output, 'games', id);
  fs.mkdirSync(install, {recursive:true});
  const exe = path.join(install, 'fixture.exe');
  fs.writeFileSync(exe, 'Path fixture');
  const unavailable=!baseline&&i>=9;
  const custom=path.join(profile,'custom-artwork',id+'.jpg');
  const cover=path.join(fixture,id+'.jpg');
  if(unavailable&&fs.existsSync(cover))fs.copyFileSync(cover,custom);
  return {
    Name:name, SteamAppId:unavailable?'':id, ExePath:i < 9 ? exe : unavailable?'offline-'+id+'.exe':'steam://rungameid/'+id,
    InstallDirectory:i < 9 ? install : '', ...(unavailable&&fs.existsSync(custom)?{CustomArtworkPath:custom}:{}),
    LibraryId:String(i+1).padStart(32,'0'), IsPinned:i%3===0, PlayedSeconds:i*8321,
    LastLaunchUtc:i%3===0 ? '2026-12-01T14:00:00Z' : null, migrationTestTag:'preserve'
  };
});
function liveFixtureForScreens(){return !!process.env.PLAYSPACE_DESIGN_TEST_ROOT;}
if (!baseline && process.env.PLAYSPACE_TEST_GAME_EXE) {
  const install=path.join(output,'games','launch-fixture');
  fs.mkdirSync(install,{recursive:true});
  const exe=path.join(install,'PlaySpace.Redesign.Fixture.exe');
  fs.copyFileSync(process.env.PLAYSPACE_TEST_GAME_EXE,exe);
  games.push({Name:'PlaySpace D3D Fixture',ExePath:exe,InstallDirectory:install,LibraryId:'0'.repeat(31)+'d',Hidden:!liveFixtureForScreens(),migrationTestTag:'preserve'});
}
fs.writeFileSync(path.join(profile, 'games.json'), JSON.stringify(games));
fs.writeFileSync(path.join(profile, 'preferences.json'), JSON.stringify({
  Language:'ru', OfflineMode:true, CloseBehavior:2, SeasonalTheme:'classic', LiveDesignAuto:false, MemeQuotes:false
}));
const exe = process.env.PLAYSPACE_NEXT_EXE ?? path.join(project, 'src-tauri/target/release/playspace-next.exe');
const port = process.env.PLAYSPACE_CDP_PORT ?? '9471';
const liveFixture = process.env.PLAYSPACE_DESIGN_TEST_ROOT;
const testKey = liveFixture ? fs.readFileSync(path.join(liveFixture,'design-public-key.txt'),'utf8').trim() : undefined;
const child = spawn(exe, [], {
  cwd:root, windowsHide:true, stdio:'ignore',
  env:{...process.env,...(testKey?{PLAYSPACE_DESIGN_TEST_PUBLIC_KEY:testKey}:{}), PLAYSPACE_NEXT_PROFILE:profile, WEBVIEW2_USER_DATA_FOLDER:path.join(output, 'webview'),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+port+' --remote-debugging-address=127.0.0.1'}
});
const report = {exe, label, screens:[], measurements:{}, checks:[]};
let browser;

async function screenshot(page, name) {
  const filename = label + '-' + name + '.png';
  await page.screenshot({path:path.join(screens, filename), timeout:12000, animations:'disabled'});
  report.screens.push(filename);
}
function counters() {
  return JSON.parse(execFileSync('powershell.exe',[
    '-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'redesign-counters.ps1'),
    '-LauncherId',String(child.pid)
  ], {windowsHide:true, timeout:25000, encoding:'utf8'}));
}
async function measure(name, millis = 8000) {
  const a = counters();
  await delay(millis);
  const b = counters();
  const elapsed = (b.ms - a.ms) / 1000;
  report.measurements[name] = {
    elapsed, cpuPercent: 100 * (b.cpu-a.cpu) / elapsed / b.cores,
    gpuEnginePercentSum: a.gpu === null || b.gpu === null || a.gpu > b.gpu ? null : 100*(b.gpu-a.gpu)/1e7/elapsed,
    workingSetMiB: b.memory/1048576, privateMiB:b.privateBytes/1048576,
    dedicatedGpuMiB:b.vram === null ? null : b.vram/1048576
  };
}

(async()=>{
  try {
    assert(child.pid, 'Cannot launch ' + exe);
    for(let i=0;i<60;i++){
      try { browser=await playwright.chromium.connectOverCDP('http://127.0.0.1:'+port, {timeout:800}); break; }
      catch { if(child.exitCode!==null) throw Error('Desktop exit '+child.exitCode); await delay(350); }
    }
    assert(browser, 'Desktop WebView2 unavailable');
    const context=browser.contexts()[0];
    const page=context.pages()[0]??await context.waitForEvent('page', {timeout:8000});
    page.on('pageerror', e => (report.pageErrors ??= []).push(e.message));
    if (!baseline) await require('./decline-analytics.cjs')(page);
    const cdp=await context.newCDPSession(page);
    await cdp.send('Emulation.setDeviceMetricsOverride',{width:1440,height:940,deviceScaleFactor:1,mobile:false});
    try { await page.locator('.games-grid .cover img').first().waitFor({timeout:14000}); }
    catch (error) {
      await screenshot(page, 'startup-error').catch(()=>{});
      console.error(page.url(), (await page.locator('body').innerText()).slice(0,1600));
      throw error;
    }
    report.readyAt = await page.evaluate(() => performance.now());
    if (baseline) {
      await screenshot(page, 'library');
      if (measures) await measure('classic');
      const setWinter = () => window.__TAURI_INTERNALS__.invoke('request', {
        operation:'workspace', payload:{area:'settings',action:'save',value:{SeasonalTheme:'winter'}}
      });
      await page.clock.setFixedTime(new Date(2026, 11, 31, 16, 0));
      await page.evaluate(setWinter);
      await page.locator('.winter-theme .winter-banner').waitFor({timeout:12000});
      await page.emulateMedia({reducedMotion:'no-preference'});
      await screenshot(page, 'winter');
      if (measures) await measure('winter');
      return;
    }
    const invoke=(operation,payload)=>page.evaluate(({operation,payload})=>
      window.__TAURI_INTERNALS__.invoke('request',{operation,payload}),{operation,payload});
    const tool=label=>page.getByRole('button',{name:label,exact:true}).first();
    const themeState=theme=>page.locator('.app-shell[data-atmosphere="'+theme+'"]');
    const useTheme=async (theme,extra={})=>{
      await invoke('workspace',{area:'settings',action:'save',value:{Atmosphere:{theme,quality:'minimal',...extra}}});
      await themeState(theme).waitFor({timeout:11000});
    };
    if (windows) {
      const state=()=>invoke('window_action',{action:'state'});
      async function expectWindow(expected){
        for(let attempt=0;attempt<25;attempt++){
          const observed=await state();
          if(Object.entries(expected).every(([key,value])=>observed[key]===value))return;
          await delay(200);
        }
        throw new Error('Expected native window state '+JSON.stringify(expected)+' but got '+JSON.stringify(await state()));
      }
      await cdp.send('Emulation.clearDeviceMetricsOverride');
      await expectWindow({visible:true,minimized:false,maximized:false});
      await tool('Развернуть окно').click();
      await expectWindow({visible:true,maximized:true});
      await tool('Восстановить окно').click();
      await expectWindow({visible:true,maximized:false});
      await tool('Полноэкранный режим').click();
      await expectWindow({visible:true,fullscreen:true});
      await tool('Полноэкранный режим').and(page.locator('[aria-pressed="true"]')).waitFor({timeout:8000});
      await page.keyboard.press('F11');
      await expectWindow({visible:true,fullscreen:false});
      await useTheme('new-year',{quality:'high'});
      await page.emulateMedia({reducedMotion:'no-preference'});
      await page.locator('.atmosphere-particles').waitFor();
      await tool('Свернуть окно').click();
      await expectWindow({visible:false,minimized:true});
      await page.locator('.app-shell[data-paused="true"]').waitFor({timeout:8000});
      assert.equal(await page.locator('.atmosphere-particles').count(),0);
      if(measures)await measure('minimized');
      await invoke('window_action',{action:'show'});
      await expectWindow({visible:true,minimized:false});
      await page.locator('.atmosphere-particles').waitFor();
      await invoke('workspace',{area:'settings',action:'save',value:{CloseBehavior:1}});
      await tool('Закрыть окно').click();
      await expectWindow({visible:false});
      await page.locator('.app-shell[data-paused="true"]').waitFor({timeout:8000});
      if(measures)await measure('tray');
      await invoke('window_action',{action:'show'});
      await expectWindow({visible:true,minimized:false});
      await page.locator('.atmosphere-particles').waitFor();
      report.checks.push('native maximize, restore, fullscreen, minimize, tray close and effect pause');
      console.log('PASS native window controls and visual suspension');
      return;
    }
    if (process.argv.includes('--preview')) {
      await screenshot(page,'cycle-1-library');
      await useTheme('new-year');
      await page.locator('.atmosphere-banner-image').waitFor();
      await screenshot(page,'cycle-1-new-year');
      await tool('Cyberpunk 2077').click();
      await page.getByRole('heading',{name:'Cyberpunk 2077',exact:true}).waitFor();
      await page.locator('.hero-backdrop .art-frame > img').waitFor({timeout:8000}).catch(()=>{});
      await screenshot(page,'cycle-1-game');
      await tool('Производительность').click();
      await page.locator('.diag-stack').first().waitFor();
      await screenshot(page,'cycle-1-performance');
      return;
    }
    const nav = label => page.locator('.sidebar nav').getByRole('button',{name:label,exact:true});
    const save = value => invoke('workspace',{area:'settings',action:'save',value});
    const goLibrary = () => nav('Библиотека').click();
    const waitImg = () => page.waitForFunction(()=>document.querySelectorAll('.games-grid .cover .art-frame>img').length>=8,
      {timeout:14000});
    const note = name => { report.checks.push(name); console.log('PASS '+name); };
    const screenName = name => screenshot(page, name);
    page.setDefaultTimeout(13000);
    await waitImg();
    await screenName('library-classic');
    if(measures)await measure('classic');
    const cards=page.locator('.game-card');
    const before=await cards.count();
    assert.equal(before,games.filter(game=>!game.Hidden).length);
    await page.keyboard.press('Control+k');
    await page.keyboard.insertText('Cyberpunk');
    await page.waitForFunction(()=>document.querySelectorAll('.game-card').length===1);
    await tool('Очистить поиск').click();
    await tool('Установленные').click();
    await page.waitForFunction(n=>document.querySelectorAll('.game-card').length===n-3,before);
    await tool('Все игры').click();
    await tool('Компактная сетка').click();
    await tool('Список').click();
    await page.locator('.games-grid.rows').waitFor();
    await tool('Сетка').click();
    await tool('Фильтры').click();
    const coverSize=page.getByRole('slider',{name:'Размер обложек',exact:true});
    await coverSize.fill('240');
    await page.waitForFunction(()=>getComputedStyle(document.querySelector('.games-grid')).getPropertyValue('--cover-width').trim()==='240px');
    await coverSize.fill('165');
    await tool('Фильтры').click();
    await tool('Избранное').click();
    assert((await cards.count())>0 && (await cards.count())<before);
    await tool('Все игры').click();
    await tool('Закрепить Portal 2').count().then(async n=>{
      if(n)await tool('Закрепить Portal 2').click();
      else await tool('Открепить Portal 2').click();
    });
    await page.getByText('Готово',{exact:true}).first().waitFor();
    await tool('Закрыть уведомление').click();
    note('search, installed filter, favorites, cover densities, list and pin');

    await page.emulateMedia({reducedMotion:'no-preference'});
    await useTheme('new-year',{quality:'high',countdown:true,greetings:true});
    await page.locator('.atmosphere-particles').waitFor();
    await screenName('library-new-year');
    if(measures)await measure('new-year-high');
    await useTheme('new-year',{quality:'minimal'});
    await page.locator('.atmosphere-scene[data-quality="minimal"]').waitFor();
    assert.equal(await page.locator('.atmosphere-particles').count(),0);
    if(measures)await measure('new-year-minimal');
    for(const theme of (process.argv.includes('--quick')?[]:['winter','spring','summer','autumn','christmas','easter','halloween','space','anniversary'])){
      await useTheme(theme);
      await page.locator('.atmosphere-background').evaluate(img=>img.decode());
      await screenName('library-'+theme);
    }
    async function at(month,day,year){
      await page.clock.setFixedTime(new Date(year,month-1,day,23,58));
      await page.evaluate(()=>window.dispatchEvent(new Event('focus')));
    }
    await at(12,31,2026);
    await save({Atmosphere:{theme:'auto',quality:'high',countdown:true}});
    await themeState('new-year').waitFor({timeout:11000});
    await page.getByRole('heading',{name:'С наступающим Новым годом!'}).waitFor();
    await page.locator('.season-countdown').waitFor();
    await at(1,1,2027);
    await page.getByRole('heading',{name:'С Новым годом!'}).waitFor();
    assert.equal(await page.locator('.season-countdown').count(),0);
    await at(1,6,2027);
    await page.getByRole('heading',{name:'С Новым годом!'}).waitFor({state:'hidden'});
    await at(1,9,2027);
    await themeState('winter').waitFor();
    await at(3,1,2027);
    await themeState('spring').waitFor();
    await page.emulateMedia({reducedMotion:'reduce'});
    await page.locator('.app-shell[data-motion="false"]').waitFor();
    assert.equal(await page.locator('canvas.atmosphere-particles').count(),0);
    await page.emulateMedia({reducedMotion:'no-preference'});
    await useTheme('new-year',{quality:'high'});
    await tool('Свернуть баннер').click();
    await page.locator('.atmosphere-banner.folded').waitFor();
    await tool('Развернуть баннер').click();
    note('date boundaries, countdown, banner collapse, all seasons, five holidays, reduced motion');

    await tool('Cyberpunk 2077').click();
    await page.getByRole('heading',{name:'Cyberpunk 2077',exact:true}).waitFor();
    await page.locator('.hero-backdrop .art-frame > img').waitFor({timeout:10000});
    await page.locator('.game-center-poster .art-frame > img').waitFor();
    await screenName('game-hub');
    await page.locator('.game-properties').getByText('Steam App ID',{exact:true}).waitFor();
    await page.locator('.game-properties').getByText('Путь запуска',{exact:true}).waitFor();
    await page.locator('.game-tabs').getByRole('button',{name:'Графика',exact:true}).click();
    await page.getByText('Профили производительности',{exact:true}).waitFor();
    await page.locator('.game-tabs').getByRole('button',{name:'Параметры игры',exact:true}).click();
    await page.getByLabel('Параметры запуска',{exact:true}).waitFor();
    await page.locator('.game-tabs').getByRole('button',{name:'Сохранения',exact:true}).click();
    await page.locator('.native-panel[aria-label="Сохранения"]').waitFor();
    await nav('Мастерская модов').click();
    await page.locator('.native-panel[aria-label="Моды"]').waitFor();
    await page.locator('.native-panel .game-select select').selectOption(games.find(g=>g.Name==='Valheim').LibraryId);
    await page.getByRole('button',{name:'Загрузить каталог',exact:true}).waitFor();
    await screenName('workshop');
    await nav('Производительность').click();
    await page.getByRole('region',{name:'PlaySpace Performance'}).waitFor();
    await page.locator('.chart-line').first().waitFor({timeout:18000});
    await screenName('performance');
    await nav('Doctor').click();
    const doctor=page.getByRole('region',{name:'PlaySpace Doctor'});
    await doctor.waitFor();
    await screenName('doctor');
    const fast=doctor.getByRole('button',{name:/Быстрая проверка|Быстрая диагностика|Быстрая/}).first();
    await fast.click();
    await page.locator('.doctor-finding').first().waitFor({timeout:28000}).catch(async ()=>{
      const history=await invoke('doctor',{action:'history'});
      assert(history.reports?.length || history.items?.length,'Doctor did not save a report');
    });
    await screenName('diagnostics');
    note('game hub, launch settings, saves, workshop, Performance and Doctor report');

    await tool('Открыть настройки').click();
    await page.getByRole('textbox',{name:'Поиск по настройкам'}).fill('Steam');
    await page.getByText('Steam ID',{exact:true}).waitFor();
    await page.getByRole('textbox',{name:'Поиск по настройкам'}).fill('');
    await screenName('settings');

    await page.evaluate(()=>{
      const original=window.fetch;
      window.playSpaceProjectLinkCalls=[];
      window.fetch=(input,init)=>{
        let params;
        try { params=JSON.parse(init?.body); } catch { /* Most fetches are unrelated to IPC. */ }
        if(params?.operation==='project_link'){
          window.playSpaceProjectLinkCalls.push(params.payload);
          return Promise.resolve(new Response(JSON.stringify({opened:true}),{
            headers:{'Content-Type':'application/json','Tauri-Response':'ok'},
          }));
        }
        return original.call(window,input,init);
      };
      window.restorePlaySpaceFetch=()=>{window.fetch=original;};
    });
    try {
      await page.locator('.sidebar .project-links').getByRole('button',{name:'Поддержать проект',exact:true}).click();
      const support=page.getByRole('region',{name:'Добровольная поддержка PlaySpace',exact:true});
      await support.getByText(/PlaySpace — полностью бесплатный проект/).waitFor();
      assert.equal(await support.getByRole('listitem').count(),5);
      const ru=support.getByRole('link',{name:'Поддержать через Robokassa',exact:true});
      assert.equal(await ru.getAttribute('href'),'https://auth.robokassa.ru/merchant/Invoice/IYhjSKAkQEeZj7JPhZEHwA');
      assert.deepEqual(await page.evaluate(()=>window.playSpaceProjectLinkCalls),[]);
      await screenName('project-support-ru');
      await cdp.send('Emulation.setDeviceMetricsOverride',{width:640,height:540,deviceScaleFactor:1,mobile:false});
      assert(await support.evaluate(section=>section.scrollWidth<=section.clientWidth+1),'Support section overflows at 640px');
      await screenName('project-support-narrow');
      await cdp.send('Emulation.setDeviceMetricsOverride',{width:1440,height:940,deviceScaleFactor:1,mobile:false});
      await ru.click();
      await support.getByRole('link',{name:'Оферта и реквизиты',exact:true}).click();
      await page.locator('.language-switch').selectOption('en');
      const en=page.getByRole('link',{name:'Support via Robokassa',exact:true});
      assert.equal(await en.getAttribute('href'),'https://auth.robokassa.ru/merchant/Invoice/KL10bltZtkCT1pfk7R0EVQ');
      await en.click();
      await screenName('project-support-en');
      await page.waitForFunction(()=>window.playSpaceProjectLinkCalls.length===3);
      assert.deepEqual(await page.evaluate(()=>window.playSpaceProjectLinkCalls),[
        {id:'donate',language:'ru'},{id:'offer',language:'ru'},{id:'donate',language:'en'},
      ]);
    } finally {
      await page.evaluate(()=>window.restorePlaySpaceFetch());
      await page.locator('.language-switch').selectOption('ru');
    }
    note('support information, RU/EN Robokassa and voluntary native link activation');

    await tool('Сезонное оформление').click();
    await page.locator('#atmosphere-theme').selectOption('winter');
    await tool('Показать выбранную тему').click();
    await themeState('winter').waitFor();
    await tool('Сохранить').click();
    await page.waitForFunction(async()=> (await window.__TAURI_INTERNALS__.invoke('request',
      {operation:'workspace',payload:{area:'settings',action:'get'}})).Atmosphere?.theme==='winter');
    await screenName('atmosphere-settings');
    await tool('Live Design').click();
    await page.getByRole('region',{name:'PlaySpace Live Design'}).waitFor();
    await screenName('live-design-settings');
    const check = () => invoke('live_design',{action:'sync'});
    const current = async()=> (await invoke('live_design',{action:'get'})).revision;
    assert.equal((await check()).state,'offline');
    if(liveFixture){
      await save({OfflineMode:false});
      const pick=number=>fs.copyFileSync(path.join(liveFixture,'manifest-'+number+'.json'),path.join(liveFixture,'manifest.json'));
      pick(1);
      await tool('Проверить обновления').click();
      await page.getByRole('region',{name:'PlaySpace Live Design'}).getByText('Оформление обновлено.',{exact:true}).waitFor();
      assert.equal(await current(),1);
      pick(2);
      assert.equal((await check()).state,'installed');
      assert.equal(await current(),2);
      await save({OfflineMode:true});
      assert.equal((await check()).state,'offline');
      assert.equal(await current(),2);
      await invoke('live_design',{action:'rollback'});
      assert.equal(await current(),1);
      await save({OfflineMode:false});
      for(const revision of [3,4,5]){
        pick(revision);
        await assert.rejects(check);
        assert.equal(await current(),1);
      }
      await save({OfflineMode:true});
      await page.reload();
      await themeState('winter').waitFor();
      assert.equal(await current(),1);
      note('signed fixture download, invalid signature, hash, version, offline cache, rollback and restart');
    }else{
      const data=await invoke('live_design',{action:'get'});
      assert.equal(data.available, process.argv.includes('--design-configured'));
      note('offline Live Design and bundled scenes');
    }

    await tool('Открыть загрузки').click();
    await page.getByRole('region',{name:'Загрузки',exact:true}).waitFor();
    await screenName('downloads');
    await tool('Режим большого экрана').click();
    await page.locator('.controller-shade .controller-games button').first().waitFor();
    await screenName('big-picture');
    await page.keyboard.press('Escape');
    await page.locator('.controller-shade').waitFor({state:'hidden'});
    await goLibrary();
    await page.locator('.language-switch').selectOption('en');
    await page.getByRole('heading',{name:'Library',exact:true}).waitFor();
    await page.getByRole('button',{name:'Installed',exact:true}).waitFor();
    await page.locator('.language-switch').selectOption('ru');
    await goLibrary();
    note('settings search, preview, preferences persistence, downloads, controller, RU/EN');

    for (const [width,height,deviceScaleFactor] of [
      [1024,768,1],[1280,720,1],[1366,768,1],[1920,1080,1],[2560,1440,1],[3840,2160,1],
      [1024,768,1.25],[853,720,1.5],[731,617,1.75],[640,540,2]
    ]){
      await cdp.send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor,mobile:false});
      const fits=await page.evaluate(()=>{
        const elem=document.querySelector('main');
        return document.documentElement.scrollWidth<=innerWidth+1&&elem.scrollWidth<=elem.clientWidth+1;
      });
      assert(fits,'Horizontal overflow at '+[width,height,deviceScaleFactor].join(' × '));
    }
    await cdp.send('Emulation.setDeviceMetricsOverride',{width:1199,height:1312,deviceScaleFactor:1,mobile:false});
    await useTheme('new-year',{quality:'high',countdown:false});
    await screenName('reference-1199x1312');
    await cdp.send('Emulation.setDeviceMetricsOverride',{width:1440,height:940,deviceScaleFactor:1,mobile:false});
    note('six resolutions and 100/125/150/175/200% equivalent DPR');

    if(process.env.PLAYSPACE_TEST_GAME_EXE){
      await useTheme('new-year',{quality:'high',pauseInGame:true});
      await page.locator('.atmosphere-particles').waitFor();
      if(liveFixtureForScreens())await tool('Играть · PlaySpace D3D Fixture').click();
      else await invoke('launch',{id:'0'.repeat(31)+'d'});
      await page.locator('.app-shell[data-paused="true"]').waitFor({timeout:12000});
      assert.equal(await page.locator('.atmosphere-particles').count(),0);
      if(measures)await measure('game-effects-paused');
      await page.locator('.app-shell[data-paused="false"]').waitFor({timeout:43000});
      await page.locator('.atmosphere-particles').waitFor();
      note('real D3D11 fixture launch, effects paused and restored');
    }
    if(measures){
      await invoke('window_action',{action:'minimize'});
      await page.locator('.app-shell[data-paused="true"]').waitFor({timeout:8000});
      assert.equal((await invoke('window_action',{action:'state'})).minimized,true);
      await measure('minimized');
      await invoke('window_action',{action:'show'});
      await page.locator('.app-shell[data-paused="false"]').waitFor({timeout:8000});
    }
    const persisted=JSON.parse(fs.readFileSync(path.join(profile,'games.json'),'utf8'));
    assert.equal(persisted.length,games.length);
    assert(persisted.every(item=>item.migrationTestTag==='preserve'));
    assert.deepEqual(report.pageErrors??[],[]);
    note('preserved profile data and no WebView2 page errors');
  } finally {
    fs.writeFileSync(path.join(resultRoot, (liveFixture?'live-design-desktop':label+'-desktop') + '.json'), JSON.stringify(report,null,2));
    if (browser) await browser.close().catch(()=>{});
    if (child.exitCode===null) child.kill();
  }
})().catch(error=>{console.error(error);process.exitCode=1;});
