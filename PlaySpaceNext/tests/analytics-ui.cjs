// Run after npm run build. A fresh browser with mocked Tauri IPC and synthetic
// profile state tests real React UI without opening network connections or a user profile.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
let pw;
try { pw = require('playwright-core'); }
catch { pw = require(process.env.PLAYSPACE_PLAYWRIGHT_PACKAGE ?? path.join(process.env.USERPROFILE, '.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright')); }
const output = path.resolve(process.env.PLAYSPACE_TEST_REPORT_DIR ?? path.join(__dirname, '../test-results/analytics-ui'));
const dist = path.resolve(__dirname, '../dist');
const origin = 'http://127.0.0.1:1420';
const failures = [], checks = [];
const config = require('../remote/config.json');
fs.mkdirSync(output, {recursive:true});

function mockTauri({config}) {
  window.isTauri = true;
  window.calls = [];
  const off = {decided:false, enabled:false, errors:false, configured:true, queued:0, installationId:null};
  const status = JSON.parse(sessionStorage.getItem('status')) ?? {...off};
  const prefs = {Language:localStorage.getItem('playspace.language') || 'ru', ReduceMotion:true, Atmosphere:{theme:'new-year', motion:false}};
  const save = () => {sessionStorage.setItem('status',JSON.stringify(status)); return {...status};};
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener:()=>{}};
  window.__TAURI_INTERNALS__ = {
    metadata:{currentWindow:{label:'main'},currentWebview:{windowLabel:'main',label:'main'}},
    transformCallback:() => 3,
    invoke:async (cmd,args) => {
      if (cmd.startsWith('analytics_')) window.calls.push([cmd,args]);
      switch (cmd) {
        case 'analytics_status': return {...status};
        case 'analytics_consent':
          if (args.enabled && window.rejectIdentity && status.installationId) {
            Object.assign(status, {decided:true, enabled:false, errors:false, queued:0});
            save();
            throw 'analytics_identity_conflict';
          }
          Object.assign(status, args, {decided:true});
          if (args.enabled) status.installationId ??= '00000000-0000-4000-8000-000000000001';
          else status.queued = 0;
          return save();
        case 'analytics_track': status.queued++; save(); return;
        case 'analytics_activity': return;
        case 'analytics_clear_queue': status.queued=0; return save();
        case 'analytics_reset_id': status.installationId='00000000-0000-4000-8000-000000000002'; status.queued=0; return save();
        case 'analytics_delete_data':
          Object.assign(status,{enabled:false, errors:false, queued:0});
          save();
          if (window.failDelete) throw 'analytics_unavailable';
          status.installationId=null;
          return save();
        case 'request': {
          const {operation,payload}=args;
          if (operation==='workspace') {
            if (payload.action==='save') Object.assign(prefs,payload.value);
            return {...prefs};
          }
          if (operation==='bootstrap') return {games:[],tools:[],legacyAvailable:false,profileFolder:''};
          if (operation==='runtime') return {sessions:[],downloads:[]};
          if (operation==='performance') return {active:[],notices:[]};
          if (operation==='live_design') return {available:false,offline:false,designSystem:'1.0',manifest:null};
          if (operation==='remote_config') return {config,announcements:[],translations:{ru:{},en:{}},status:{source:'embedded',revision:0}};
          if (operation==='autostart') return {enabled:false};
          if (operation==='scan') return {added:window.added || 0};
          return {};
        }
        default: return false;
      }
    },
  };
}

(async()=>{
  const browser=await pw.chromium.launch({channel:'msedge',headless:true,args:['--disable-gpu','--disable-background-networking']});
  try {
    const context=await browser.newContext({viewport:{width:1280,height:840},reducedMotion:'reduce',serviceWorkers:'block'});
    await context.route('**/*',async route=>{
      const url=new URL(route.request().url());
      const file=path.resolve(dist,'.'+(url.pathname==='/'?'/index.html':decodeURIComponent(url.pathname)));
      if (url.origin!==origin || !file.startsWith(dist+path.sep)) {
        failures.push('unexpected request'); await route.abort(); return;
      }
      if (!fs.existsSync(file)) {await route.fulfill({status:404,body:''}); return;}
      await route.fulfill({path:file});
    });
    await context.addInitScript(mockTauri,{config});
    const page=await context.newPage();
    page.setDefaultTimeout(16000);
    page.on('pageerror', e=>failures.push(e.message));
    const btn=name=>page.getByRole('button',{name,exact:true});
    const prompt=page.getByRole('dialog');
    const status=()=>page.evaluate(()=>JSON.parse(sessionStorage.getItem('status')));
    const events=()=>page.evaluate(()=>window.calls.filter(([cmd])=>cmd==='analytics_track').map(([,args])=>args.event));
    const shot=async label=>{ await page.screenshot({path:path.join(output,label+'.png'),animations:'disabled'}); };
    const identityConflict=async en=>{
      const current=await status();
      assert(!current.enabled && current.installationId);
      const before=await events();
      const checkbox=page.getByRole('checkbox',{name:en?/Usage statistics/:/Статистика использования/});
      await page.evaluate(()=>{window.rejectIdentity=true;});
      await checkbox.press('Space');
      const alert=page.getByRole('alert').filter({hasText:en?'The server rejected this ID.':'Сервер отклонил идентификатор.'});
      await alert.waitFor();
      const message=await alert.innerText();
      assert(message.includes(en?'Analytics is off.':'Статистика выключена.'));
      assert(message.includes(en?'After resetting the ID':'После сброса ID'));
      assert(!message.includes('analytics_identity_conflict'));
      assert.equal(await checkbox.isChecked(),false);
      assert.equal((await status()).installationId,current.installationId);
      assert.deepEqual(await events(),before);
      assert(await btn(en?'Delete data':'Удалить данные').isEnabled());
      assert(await btn(en?'Reset ID':'Сбросить ID').isEnabled());
      const visible=await alert.evaluate(el=>new Promise(resolve=>{
        const observer=new IntersectionObserver(([entry])=>{
          observer.disconnect();
          resolve(entry.intersectionRatio>=0.99);
        });
        observer.observe(el);
      }));
      assert(visible,'ID conflict alert should be visible without scrolling');
      assert(await alert.evaluate(el=>el.scrollWidth-el.clientWidth<=1));
      await shot(en?'identity-conflict-en':'identity-conflict-ru');
      await page.evaluate(()=>{window.rejectIdentity=false;});
      checks.push((en?'EN':'RU')+' ID conflict via keyboard, localized alert visible without scrolling, analytics off, previous ID retained, both recovery actions available');
    };
    const settings=async()=>{
      await btn('Открыть настройки').click();
      await btn('Конфиденциальность').click();
      await page.getByRole('heading',{name:'Аналитика и диагностика'}).waitFor();
    };
    await page.goto(origin);
    await prompt.waitFor();
    await shot('consent-ru');
    assert.equal(await status(),null);
    assert.deepEqual(await events(),[]);
    const accept=await btn('Разрешить').boundingBox(),decline=await btn('Отказаться').boundingBox();
    assert.equal(accept.width,decline.width);
    assert.equal(accept.height,decline.height);
    assert.equal(await prompt.getByRole('checkbox').isChecked(),false);
    await page.getByText('Подробнее',{exact:true}).click();
    await page.getByText('Что получает PlaySpace').waitFor();
    await page.keyboard.press('Escape');
    await prompt.waitFor({state:'hidden'});
    assert.equal(await status(),null);
    await settings();
    assert.equal(await btn('Сбросить ID').isDisabled(),true);
    assert.deepEqual(await events(),[]);
    checks.push('Matching consent actions, details and Escape, no ID on dismiss');
    await page.reload();
    await btn('Отказаться').click();
    await prompt.waitFor({state:'hidden'});
    assert.equal((await status()).installationId,null);
    await page.reload();
    await settings();
    assert.equal(await prompt.count(),0);
    assert.deepEqual(await events(),[]);
    checks.push('Decline persists after reload, analytics off and launcher remains usable');
    await shot('privacy-off-ru');
    const usage=page.getByRole('checkbox',{name:/Статистика использования/});
    const errors=page.getByRole('checkbox',{name:/Отчёты об ошибках/});
    assert.equal(await errors.isDisabled(),true);
    await usage.check();
    assert.equal((await status()).errors,false);
    await errors.check();
    assert.equal((await status()).errors,true);
    await page.reload();
    await btn('Найти игры').click();
    await page.evaluate(()=>{window.added=1;});
    await btn('Найти игры').click();
    await settings();
    assert.deepEqual(await events(),['app_ready','library_opened','game_import_completed','settings_opened']);
    await shot('privacy-on-ru');
    await btn('Очистить очередь').click();
    assert.equal((await status()).queued,0);
    await btn('Сбросить ID').click();
    await prompt.getByRole('button',{name:'Отмена'}).click();
    assert.ok((await status()).installationId.endsWith('1'));
    await btn('Сбросить ID').click();
    await prompt.getByRole('button',{name:'Сбросить ID'}).click();
    assert.ok((await status()).installationId.endsWith('2'));
    checks.push('Opt-in, independent diagnostics, real section and successful import only, clear and confirm reset');
    await usage.uncheck();
    assert.equal((await status()).errors,false);
    assert.equal((await status()).enabled,false);
    await identityConflict(false);
    await page.evaluate(()=>{window.failDelete=true;});
    await btn('Удалить данные').click();
    await btn('Удалить безвозвратно').click();
    await page.getByRole('alert').waitFor();
    assert.ok((await status()).installationId);
    await page.evaluate(()=>{window.failDelete=false;});
    await btn('Удалить данные').click();
    await btn('Удалить безвозвратно').click();
    assert.equal((await status()).installationId,null);
    checks.push('Revoke, deletion failure preserves retry, confirmed deletion');
    await page.evaluate(()=>{sessionStorage.removeItem('status');localStorage.setItem('playspace.language','en');});
    await page.setViewportSize({width:980,height:660});
    await page.reload();
    await prompt.waitFor();
    await shot('consent-en');
    await prompt.getByRole('checkbox').check();
    await btn('Allow').click();
    assert.equal((await status()).errors,true);
    await btn('Open settings').click();
    await btn('Privacy').click();
    await page.getByRole('heading',{name:'Analytics and diagnostics'}).waitFor();
    await page.getByText('Data fields and privacy policy').click();
    await page.getByText('What PlaySpace receives').waitFor();
    await shot('policy-en');
    const overflow=await page.locator('.privacy-settings').evaluate(el=>el.scrollWidth-el.clientWidth);
    assert.ok(overflow<=1,'Horizontal overflow: '+overflow);
    checks.push('RU and EN, separate reports opt-in, compact settings screen');
    await page.getByText('Data fields and privacy policy').click();
    await page.getByRole('checkbox',{name:/Usage statistics/}).uncheck();
    await identityConflict(true);
    assert.deepEqual(failures,[]);
    const result={mode:'isolated Edge, mocked Tauri IPC, no server or native code',checks,failures};
    fs.writeFileSync(path.join(output,'result.json'),JSON.stringify(result,null,2));
    console.log(JSON.stringify(result));
  } finally {await browser.close();}
})().catch(err=>{console.error(err,checks,failures);process.exitCode=1;});
