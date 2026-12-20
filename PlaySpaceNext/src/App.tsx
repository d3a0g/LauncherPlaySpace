import {lazy,Suspense,useCallback,useDeferredValue,useEffect,useMemo,useRef,useState,type CSSProperties} from 'react';
import {open} from '@tauri-apps/plugin-dialog';
import {Activity,ArrowDownToLine,ArrowUpRight,Check,ChevronLeft,ChevronRight,Compass,FolderOpen,Gamepad2,Grid2X2,LayoutGrid,List,LoaderCircle,Monitor,Network,PanelLeft,Plus,Search,Settings2,ShieldCheck,SlidersHorizontal,Stethoscope,Tag,Volume2,Wrench,X} from 'lucide-react';
import {version} from '../package.json';
import {bootstrap,desktop,recommendations,request} from './api';
import {countGames,setLanguage,t,useLanguage} from './i18n';
import {filterGames,type Sort} from './library';
import type {Bootstrap,Game,Recommendation,Tool} from './types';
import {Quotes} from './Quotes';
import {ProjectLinks,ProjectSupport} from './ProjectLinks';
import {enabled,syncRemote,useRemote} from './remote';
import {RemoteAnnouncements} from './RemoteSettings';
import {EveningPicks} from './EveningPicks';
import {Performance,GamePerformance,DiagnosticNotifications,type PerformanceTab} from './Performance';
import {Doctor} from './Doctor';
import {Artwork,GameCard,isInstalled} from './LibraryCards';
import {GameCenter,type GameSection} from './GameCenter';
import {WindowControls} from './WindowControls';
import {Atmosphere,AtmosphereBanner,useCalendarDate,useMotionSafety} from './AtmosphereScene';
import {defaultAtmosphere,readAtmosphere,resolveTheme,type AtmospherePreferences,type Theme} from './atmosphere';
import {AtmosphereSettings} from './AtmosphereSettings';
import {LiveDesignSettings,useDesignChannel,useThemeArt} from './LiveDesign';
import {AnalyticsConsent,AnalyticsSettings,useAnalytics} from './AnalyticsPrivacy';
import {actionTracker} from './analytics';
import {UpdateProvider} from './AppUpdater';

const NativeTools=lazy(()=>import('./NativeTools').then(module=>({default:module.NativeTools})));

type Page='library'|'recommendations'|'mods'|'network'|'tools'|'settings'|'performance'|'doctor';
type Mode='grid'|'compact'|'list';
const navigation=[
  {id:'library',label:'Библиотека',icon:Gamepad2},
  {id:'mods',label:'Мастерская модов',icon:Wrench},
  {id:'performance',label:'Performance',icon:Activity},
  {id:'doctor',label:'Doctor',icon:Stethoscope},
  {id:'recommendations',label:'Во что поиграть',icon:Compass},
  {id:'network',label:'Сеть / WARP',icon:Network},
  {id:'tools',label:'Инструменты',icon:SlidersHorizontal},
  {id:'settings',label:'Настройки',icon:Settings2},
] as const;
const headings={library:'Библиотека',recommendations:'Рекомендации',mods:'Мастерская модов',network:'Сеть / WARP',
  tools:'Инструменты',settings:'Настройки',performance:'Производительность',doctor:'PlaySpace Doctor'} as const;
const libraryTools=['collections','duplicates','storage','history','transfer','game-updates'];
const modTools=['mods','graphics','saves','sounds'];
const settingTools=['settings','backup-settings','admin'];
const settingsTabs=[
  {id:'settings',label:'Общие'},
  {id:'privacy',label:'Конфиденциальность'},
  {id:'atmosphere',label:'Сезонное оформление'},
  {id:'live-design',label:'Live Design'},
  {id:'project-support',label:'Поддержать проект'},
];
const gamePageSize=48;
const initialData:Bootstrap={games:[],tools:[],legacyAvailable:false,profileFolder:''};
interface RuntimeView {sessions:{state:string}[];downloads:{state:string}[]}
function belongs(page:Page,tool:Tool){
  return page==='mods'?modTools.includes(tool.id):page==='network'?tool.id==='network':
    page==='settings'?settingTools.includes(tool.id):tool.id!=='controller';
}

export function App(){
  const language=useLanguage(),remote=useRemote();
  const [data,setData]=useState(initialData);
  const [prefs,setPrefs]=useState<Record<string,unknown>>({});
  const [ready,setReady]=useState(!desktop);
  const [page,setPage]=useState<Page>('library');
  const [activeTool,setActiveTool]=useState<string|null>(null);
  const privacy=useAnalytics(ready,page,activeTool==='privacy');
  const [performanceTab,setPerformanceTab]=useState<PerformanceTab>('live');
  const [diagnosticGame,setDiagnosticGame]=useState('');
  const [selected,setSelected]=useState<string|null>(null);
  const [center,setCenter]=useState(false);
  const [query,setQuery]=useState('');
  const deferredQuery=useDeferredValue(query);
  const [libraryFilter,setLibraryFilter]=useState<'all'|'installed'|'pinned'>('all');
  const [source,setSource]=useState(''),[sort,setSort]=useState<Sort>('name');
  const [mode,setMode]=useState<Mode>('grid'),[filters,setFilters]=useState(false);
  const [coverSize,setCoverSize]=useState(165);
  const [pageIndex,setPageIndex]=useState(0);
  const [sidebarQuery,setSidebarQuery]=useState('');
  const [sidebarOpen,setSidebarOpen]=useState(()=>localStorage.getItem('playspace.sidebar')!=='closed');
  const [favoritesOpen,setFavoritesOpen]=useState(false);
  const [smart,setSmart]=useState('');
  const [smartRules,setSmartRules]=useState<{name:string;days:number}[]>(()=>{
    try{const saved:unknown=JSON.parse(localStorage.getItem('playspace.smartRules')??'[]');
      return Array.isArray(saved)?saved.filter(rule=>typeof rule?.name==='string'&&Number.isInteger(rule?.days)):[];}
    catch{return [];}
  });
  const [busy,setBusy]=useState(''),[notice,setNotice]=useState(''),[error,setError]=useState('');
  const [catalogue,setCatalogue]=useState<Recommendation[]>([]),[genre,setGenre]=useState(''),[limit,setLimit]=useState(24);
  const [details,setDetails]=useState<{id:string;name:string;description:string;genres:string[];price:string}|null>(null);
  const [preview,setPreview]=useState<Theme>();
  const [activity,setActivity]=useState({playing:false,downloads:0});
  const search=useRef<HTMLInputElement>(null),content=useRef<HTMLElement>(null),inFlight=useRef<Promise<void>|null>(null);
  const busyRef=useRef(false);
  const {visible:windowVisible,reduced}=useMotionSafety();
  const date=useCalendarDate();
  const settings=useMemo(()=>ready?readAtmosphere(prefs):defaultAtmosphere,[ready,prefs]);

  const motion=!reduced&&prefs.ReduceMotion!==true&&settings.motion;
  const paused=!windowVisible||(settings.pauseInGame&&activity.playing);
  const game=data.games.find(g=>g.id===selected)??null;
  const staleDays=smart==='stale'?30:smartRules.find(rule=>'rule:'+rule.name===smart)?.days;
  const visibleGames=useMemo(()=>filterGames(data.games,deferredQuery,libraryFilter==='pinned',source,sort)
    .filter(g=>(libraryFilter!=='installed'||isInstalled(g))&&(smart==='hidden'?g.hidden:!g.hidden&&
      (!smart||(smart==='unplayed'?!g.lastLaunchUtc&&g.playedSeconds===0:
        staleDays?!!g.lastLaunchUtc&&Date.now()-Date.parse(g.lastLaunchUtc)>staleDays*86400000:g.playStatus===smart)))),
  [data.games,deferredQuery,libraryFilter,source,sort,smart,staleDays]);
  const maxPage=Math.max(0,Math.ceil(visibleGames.length/gamePageSize)-1);
  const index=Math.min(pageIndex,maxPage);
  const sidebarGames=useMemo(()=>filterGames(data.games.filter(g=>!g.hidden),sidebarQuery,false,'','name').slice(0,32),
    [data.games,sidebarQuery]);
  const genres=useMemo(()=>[...new Set(catalogue.flatMap(g=>g.categories))].sort((a,b)=>a.localeCompare(b,language)),[catalogue,language]);
  const recommended=useMemo(()=>catalogue.filter(g=>(!genre||g.categories.includes(genre))&&
    g.name.toLocaleLowerCase(language).includes(deferredQuery.toLocaleLowerCase(language))),[catalogue,deferredQuery,genre,language]);
  const replacePrefs=useCallback((next:Record<string,unknown>)=>{
    setPrefs(previous=>JSON.stringify(previous)===JSON.stringify(next)?previous:next);
  },[]);
  const design=useDesignChannel(prefs,ready,windowVisible,replacePrefs);
  const designRules=design.builtIn?undefined:design.status.manifest?.calendar;
  const theme=ready&&settings.quality!=='off'?resolveTheme(settings,date,designRules,preview):'classic';
  const themeArt=useThemeArt(design,theme,settings.backgrounds&&settings.quality!=='off',settings.decorations&&settings.quality!=='off');
  useEffect(()=>{
    if(design.message==='Оформление обновлено.'&&design.news)setNotice(t(design.message));
  },[design.message,design.news]);
  const refresh=useCallback(()=>{
    if(inFlight.current)return inFlight.current;
    const pending=Promise.all([bootstrap(),request<Record<string,unknown>>('workspace',{area:'settings',action:'get'})])
      .then(([next,preferences])=>{
        setData(old=>JSON.stringify(old)===JSON.stringify(next)?old:next);
        if(next.notice)setNotice(next.notice);
        setSelected(id=>next.games.some(g=>g.id===id)?id:next.games[0]?.id??null);
        replacePrefs(preferences);
        setReady(true);
      }).finally(()=>{inFlight.current=null;});
    inFlight.current=pending;return pending;
  },[replacePrefs]);

  const run=useCallback(async (label:string,action:()=>Promise<unknown>,reload=false)=>{
    if(busyRef.current)return;
    busyRef.current=true;
    setBusy(t(label));setError('');setNotice('');
    try{
      await action();
      if(reload)await refresh();
      setNotice(t(label==='Подготовка запуска'?'Команда запуска передана. Подготовка игры может занять некоторое время.':'Готово'));
    }catch(e){setError(String(e instanceof Error?e.message:e));}
    finally{setBusy('');busyRef.current=false;}
  },[refresh]);

  useEffect(()=>{
    if(!desktop)return;
    void refresh().catch(e=>{setReady(true);setError(String(e));});
    void request<Record<string,unknown>>('workspace',{area:'settings',action:'get'}).then(p=>{
      if(p.Language==='ru'||p.Language==='en')setLanguage(p.Language);
    }).catch(()=>{});
  },[refresh]);
  useEffect(()=>{
    if(!desktop||!windowVisible)return;
    void syncRemote().catch(()=>{});
    const timer=setInterval(()=>void syncRemote().catch(()=>{}),30000);
    return ()=>clearInterval(timer);
  },[windowVisible]);
  useEffect(()=>{
    if(!desktop||!windowVisible)return;
    const timer=setInterval(()=>void refresh().catch(()=>{}),5000);
    return ()=>clearInterval(timer);
  },[refresh,windowVisible]);
  useEffect(()=>{
    if(!desktop||!windowVisible)return;
    let active=true,pending=false;
    const update=async ()=>{
      if(pending)return;
      pending=true;
      try{
        const result=await request<RuntimeView>('runtime');
        if(!active)return;
        const playing=result.sessions.some(session=>session.state==='running');
        const downloads=result.downloads.filter(item=>item.state==='running').length;
        setActivity(old=>old.playing===playing&&old.downloads===downloads?old:{playing,downloads});
      }catch{/* Next visible poll can recover. */}
      finally{pending=false;}
    };
    void update();
    const timer=setInterval(()=>void update(),1800);
    return ()=>{active=false;clearInterval(timer);};
  },[windowVisible]);
  useEffect(()=>{document.documentElement.classList.toggle('reduce-motion',!motion);},[motion]);
  useEffect(()=>{
    if(!notice)return;
    const timeout=setTimeout(()=>setNotice(''),4500);
    return ()=>clearTimeout(timeout);
  },[notice]);
  useEffect(()=>{
    function key(e:KeyboardEvent){
      if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='k'){e.preventDefault();search.current?.focus();}
      if(e.key==='Escape')setDetails(null);
    }
    window.addEventListener('keydown',key);return ()=>window.removeEventListener('keydown',key);
  },[]);
  useEffect(()=>{
    if(page==='recommendations'&&desktop)void run('Загрузка рекомендаций',async()=>setCatalogue(await recommendations()));
  },[page,run]);
  useEffect(()=>{
    if(!enabled(page)){setPage('library');setActiveTool(null);setCenter(false);}
    if(activeTool&&!enabled(activeTool))setActiveTool(null);
  },[remote,page,activeTool]);
  useEffect(()=>{content.current?.scrollTo(0,0);},[page,center,activeTool,index]);
  useEffect(()=>{setPageIndex(0);},[query,mode,libraryFilter,source,sort,smart]);

  function changePage(next:Page){
    setActiveTool(next==='mods'?'mods':next==='network'?'network':next==='settings'?'settings':null);
    setPage(next);setCenter(false);setQuery('');setLimit(24);setPreview(undefined);setError('');
  }
  function tool(id:string){
    if(!enabled(id))return;
    if(id==='recommendations'){changePage('recommendations');return;}
    if(id!=='controller'){
      setPage(modTools.includes(id)?'mods':id==='network'?'network':
        settingTools.includes(id)||settingsTabs.some(tab=>tab.id===id)?'settings':'tools');
      setCenter(false);
    }
    if(id!=='atmosphere')setPreview(undefined);
    setActiveTool(id);setError('');
  }
  function openDiagnostics(next:'performance'|'doctor',id='',tab:PerformanceTab='live'){
    setDiagnosticGame(id);setPerformanceTab(tab);changePage(next);
  }
  const chooseGame=useCallback((id:string)=>{
    setActiveTool(null);setSelected(id);setPage('library');setCenter(true);setPreview(undefined);setError('');
  },[]);
  const launch=useCallback((target:Game)=>void run('Подготовка запуска',()=>request('launch',{id:target.id})),[run]);
  const pin=useCallback((target:Game)=>void run('Закрепление игры',()=>request('pin',{id:target.id}),true),[run]);
  const openStore=useCallback((target:Game)=>void run('Открытие Steam',()=>request('open_store',{id:target.steamAppId})),[run]);
  const gameSettings=useCallback((id:string)=>{setSelected(id);setCenter(false);setPage('tools');setActiveTool('game');},[]);
  const scan=()=>void run('Поиск установленных игр',async()=>{
    const report=actionTracker();
    if((await request<{added:number}>('scan')).added>0)report('game_import_completed');
  },true);
  const importGames=()=>void run('Импорт библиотеки',async()=>{
    const report=actionTracker();
    if((await request<{imported:number}>('import_legacy')).imported>0)report('game_import_completed');
  },true);
  const add=()=>void run('Добавление игры',async()=>{
    const path=await open({multiple:false,directory:false,filters:[{name:t('Приложения Windows'),extensions:['exe']}]});
    if(typeof path==='string'){
      const report=actionTracker();
      const added=await request<{id:string}>('save_game',{path});
      if(added?.id&&!data.games.some(g=>g.id===added.id))report('game_import_completed');
    }
  },true);
  function storeDetails(item:Recommendation){
    void run('Описание игры',async()=>setDetails(await request('store_details',{id:item.id,language})));
  }
  function filterSearch(value:string){
    if(page!=='library'&&page!=='recommendations'||activeTool){setPage('library');setActiveTool(null);setPreview(undefined);}
    setCenter(false);setQuery(value);setLimit(24);
  }
  function addSmartRule(){
    const name=window.prompt(t('Название умной коллекции'))?.trim();
    if(!name||name.length>48||smartRules.some(rule=>rule.name===name))return;
    const days=Number(window.prompt(t('Не запускалась больше дней'),'30'));
    if(!Number.isInteger(days)||days<1||days>3650)return;
    const next=[...smartRules,{name,days}];localStorage.setItem('playspace.smartRules',JSON.stringify(next));setSmartRules(next);setSmart('rule:'+name);
  }
  function removeSmartRule(){
    const next=smartRules.filter(rule=>'rule:'+rule.name!==smart);
    localStorage.setItem('playspace.smartRules',JSON.stringify(next));setSmartRules(next);setSmart('');
  }
  function renderTool(id:string,embedded=false){
    return <Suspense fallback={<div className="notice" role="status"><LoaderCircle className="spin" size={16}/>{t('Загрузка…')}</div>}><NativeTools key={id} id={id} title={id==='game'?'Параметры игры':data.tools.find(tool=>tool.id===id)?.title??id}
      games={data.games} selectedId={selected} onSelect={setSelected} onClose={()=>embedded?setCenter(false):setActiveTool(null)}
      onChanged={refresh} onPerformance={()=>openDiagnostics('performance','','settings')} onPrivacy={()=>tool('privacy')}/></Suspense>;
  }
  async function saveAtmosphere(next:AtmospherePreferences){
    const report=actionTracker();
    const value=desktop?await request<Record<string,unknown>>('workspace',{area:'settings',action:'save',value:{Atmosphere:next}}):{...prefs,Atmosphere:next};
    if(next.theme!==settings.theme&&readAtmosphere(value).theme===next.theme)report('theme_changed');
    replacePrefs(value);setPreview(undefined);
  }
  function gameSection(section:Exclude<GameSection,'overview'>){
    if(section==='performance'&&game)return <GamePerformance game={game}
      onOpen={()=>openDiagnostics('performance',game.id,'history')} onDoctor={()=>openDiagnostics('doctor',game.id)}
      onBenchmark={()=>openDiagnostics('performance',game.id,'benchmark')}/>;
    return renderTool(section,true);
  }

  const toolOpen=activeTool&&activeTool!=='controller';
  const disabled=!!busy||!desktop;
  const showCenter=page==='library'&&center&&game&&!toolOpen;
  const libraryHome=page==='library'&&!showCenter&&!toolOpen;
  const pageTitle=activeTool==='downloads'?'Загрузки':headings[page];
  const coverWidth=mode==='compact'?116:coverSize;
  return <div className={`app-shell redesign-shell theme-${theme} ${sidebarOpen?'':'sidebar-collapsed'}`}
    data-atmosphere={theme} data-motion={motion} data-paused={paused} style={{'--theme-accent':settings.quality==='off'?undefined:themeArt?.accent} as CSSProperties}>
    <Atmosphere theme={theme} options={settings} motion={motion} paused={paused} art={themeArt}/>
    {ready&&<AnalyticsConsent privacy={privacy}/>}
    {activeTool==='controller'&&renderTool('controller')}
    <header className="topbar launcher-header">
      <div className="brand" data-tauri-drag-region>
        <span className="brand-device" aria-hidden="true"><img src={remote.config.branding.logoPng?"data:image/png;base64,"+remote.config.branding.logoPng:"/playspace.png"} alt=""/>
          {settings.decorations&&(theme==='new-year'||theme==='christmas')&&<img className="brand-hat" src="/atmosphere/winter-hat.webp" alt=""/>}
        </span><strong data-tauri-drag-region>PlaySpace</strong>
      </div>
      <div className="launcher-search-region" data-tauri-drag-region>
        <div className="search launcher-search" role="search">
          <Search size={18}/><input ref={search} aria-label={t('Поиск игр')} placeholder={t('Поиск по названию…')}
            value={query} onChange={event=>filterSearch(event.target.value)}/>
          {query?<button aria-label={t('Очистить поиск')} onClick={()=>filterSearch('')}><X size={15}/></button>:<kbd>Ctrl K</kbd>}
        </div>
      </div>
      <div className="header-actions">
        <select className="language-switch" aria-label={t('Язык')} value={language} onChange={event=>{
          const next=event.target.value as 'ru'|'en';setLanguage(next);setDetails(null);
          if(desktop)void request<Record<string,unknown>>('workspace',{area:'settings',action:'save',value:{Language:next}})
            .then(replacePrefs).catch(e=>setError(String(e)));
        }}><option value="ru">RU</option><option value="en">EN</option></select>
        <button className="download-button" aria-label={t('Открыть загрузки')} title={t('Загрузки')} disabled={!desktop} onClick={()=>tool('downloads')}>
          <ArrowDownToLine size={18}/>{activity.downloads>0&&<b aria-hidden="true">{activity.downloads}</b>}
        </button>
        <DiagnosticNotifications/>
        <button className="quick-settings" aria-label={t('Открыть настройки')} title={t('Настройки')} onClick={()=>changePage('settings')}><Settings2 size={18}/></button>
        <WindowControls onError={setError}/>
      </div>
    </header>
    <aside className="sidebar">
      <nav aria-label={t('Разделы')}>
        {navigation.filter(item=>enabled(item.id)).map(item=><button key={item.id} aria-label={t(item.label)}
          title={t(item.label)} className={page===item.id?'active':''} aria-current={page===item.id?'page':undefined}
          onClick={()=>item.id==='performance'||item.id==='doctor'?openDiagnostics(item.id):changePage(item.id)}>
          <item.icon size={18}/><span>{t(item.id==='performance'?'Производительность':item.id==='doctor'?'Диагностика':item.label)}</span>
        </button>)}
        {enabled('deals')&&<button title={t('Скидки и раздачи')} aria-label={t('Скидки и раздачи')} disabled={disabled} onClick={()=>tool('deals')}>
          <Tag size={18}/><span>{t('Скидки и раздачи')}</span></button>}
      </nav>
      {sidebarOpen&&<section className="sidebar-library" aria-label={t('Быстрый выбор игры')}>
        <div className="sidebar-section-title">
          <button aria-expanded={favoritesOpen} onClick={()=>setFavoritesOpen(!favoritesOpen)}><ChevronRight size={14}/>{t('Быстрый выбор игры')}</button>
          <button aria-label={t('Добавить игру в библиотеку')} title={t('Добавить игру')} disabled={disabled} onClick={add}><Plus size={16}/></button>
        </div>
        {favoritesOpen&&<><div className="search sidebar-search"><Search size={15}/><input aria-label={t('Фильтр боковой библиотеки')}
          placeholder={t('Фильтр библиотеки')} value={sidebarQuery} onChange={event=>setSidebarQuery(event.target.value)}/></div>
          <div className="sidebar-game-list">{sidebarGames.map(item=><button key={item.id} aria-label={t('Выбрать ')+item.name}
            className={selected===item.id&&center?'current':''} onClick={()=>chooseGame(item.id)}>{item.name}</button>)}
          {!sidebarGames.length&&<p>{data.games.length?t('Игры не найдены'):t('Добавь свою первую игру')}</p>}</div></>}
      </section>}
      <div className="sidebar-tail">
        <ProjectLinks onError={setError} onSupport={()=>tool('project-support')}/>
        <button className="sidebar-bottom" aria-label={t('Режим большого экрана')} title={t('Режим большого экрана')}
          disabled={disabled} onClick={()=>tool('controller')}><Gamepad2 size={17}/><span>{t('Режим большого экрана')}</span></button>
        <button className="sidebar-bottom collapse-sidebar" title={t(sidebarOpen?'Свернуть навигацию':'Развернуть навигацию')}
          aria-label={t(sidebarOpen?'Свернуть навигацию':'Развернуть навигацию')} aria-expanded={sidebarOpen}
          onClick={()=>{localStorage.setItem('playspace.sidebar',sidebarOpen?'closed':'open');setSidebarOpen(!sidebarOpen);}}>
          <PanelLeft size={17}/><span>{t('Свернуть навигацию')}</span>
        </button>
      </div>
    </aside>
    <div className="main-shell">
      <UpdateProvider ready={ready} offline={prefs.OfflineMode===true} playing={activity.playing}>
      <main ref={content} className={libraryHome?'library-page':'workspace-page'} key={page}>
        <RemoteAnnouncements/>
        {(error||notice||busy)&&<div role={error?'alert':'status'} className={`notice launcher-notice ${error?'error':'launcher-toast'}`}>
          {busy?<LoaderCircle size={16} className="spin"/>:error?<X size={16}/>:<Check size={16}/>}<span>{t(error||busy||notice)}</span>
          {!busy&&<button aria-label={t('Закрыть уведомление')} onClick={()=>{setError('');setNotice('');}}><X size={15}/></button>}
        </div>}
        {libraryHome&&ready&&!query&&<AtmosphereBanner theme={theme} date={date} options={settings} active={windowVisible} art={themeArt}
          onSettings={()=>tool('atmosphere')}/>}
        {!showCenter&&<section className="page-heading"><div><h1>{t(pageTitle)}</h1></div>
          {libraryHome&&<div className="heading-actions">
            <button className="button" disabled={disabled||!data.legacyAvailable} onClick={importGames}><ArrowDownToLine size={16}/>{t('Импорт')}</button>
            <button className="button" disabled={disabled} onClick={add}><Plus size={16}/>{t('Добавить игру')}</button>
          </div>}
        </section>}
        {showCenter&&game&&<GameCenter key={game.id} game={game} disabled={disabled} onBack={()=>setCenter(false)}
          onLaunch={()=>launch(game)} onStore={()=>openStore(game)} renderSection={gameSection}/>}
        {toolOpen&&<>
          <nav className="workspace-tabs" aria-label={t('Инструменты игры')}>
            {page==='settings'&&settingsTabs.map(({id,label})=><button key={id}
              className={activeTool===id?'selected':''} aria-current={activeTool===id?'page':undefined} onClick={()=>tool(id)}>
              {t(label)}
            </button>)}
            {data.tools.filter(item=>belongs(page,item)&&!(page==='settings'&&item.id==='settings')).map(item=><button key={item.id}
              className={activeTool===item.id?'selected':''} aria-current={activeTool===item.id?'page':undefined}
              onClick={()=>tool(item.id)}>{t(item.title)}</button>)}
          </nav>
          {activeTool==='privacy'?<AnalyticsSettings privacy={privacy} offline={prefs.OfflineMode===true}/>:
            activeTool==='atmosphere'?<AtmosphereSettings options={settings} theme={theme} preview={preview} onPreview={setPreview} onSave={saveAtmosphere}/>:
            activeTool==='live-design'?<LiveDesignSettings channel={design} theme={theme} version={version}/>:
              activeTool==='project-support'?<ProjectSupport/>:renderTool(activeTool)}
        </>}
        {page==='performance'&&!toolOpen&&<Performance key={diagnosticGame+performanceTab} games={data.games} game={diagnosticGame}
          initial={performanceTab} onDoctor={()=>openDiagnostics('doctor',diagnosticGame)} onGraphics={id=>{setSelected(id);tool('graphics');}}/>}
        {page==='doctor'&&!toolOpen&&<Doctor key={diagnosticGame} games={data.games} initialGame={diagnosticGame}
          onChanged={refresh} onTool={(id,gameId)=>{setSelected(gameId);tool(id);}}/>}
        {libraryHome&&<>
          <div className="toolbar library-toolbar">
            <div className="library-segments" aria-label={t('Фильтр библиотеки')}>
              {(['all','installed','pinned'] as const).map((value,i)=><button key={value} aria-pressed={libraryFilter===value}
                className={libraryFilter===value?'selected':''} onClick={()=>setLibraryFilter(value)}>{t(['Все игры','Установленные','Избранное'][i])}</button>)}
            </div>
            <div className="library-controls">
              <select aria-label={t('Порядок')} value={sort} onChange={event=>setSort(event.target.value as Sort)}>
                <option value="name">{t('По названию')}</option><option value="recent">{t('Недавно запускались')}</option>
                <option value="playtime">{t('По времени игры')}</option>
              </select>
              <button className={`button ${filters?'selected':''}`} aria-expanded={filters} title={t('Фильтры')} onClick={()=>setFilters(!filters)}>
                <SlidersHorizontal size={16}/><span>{t('Фильтры')}</span></button>
              <div className="view-switch" aria-label={t('Вид библиотеки')}>
                {([{id:'grid',label:'Сетка',icon:LayoutGrid},{id:'compact',label:'Компактная сетка',icon:Grid2X2},{id:'list',label:'Список',icon:List}] as const)
                  .map(item=><button key={item.id} aria-label={t(item.label)} title={t(item.label)} aria-pressed={mode===item.id}
                    className={mode===item.id?'selected':''} onClick={()=>setMode(item.id)}><item.icon size={17}/></button>)}
              </div>
            </div>
          </div>
          {filters&&<div className="filter-panel">
            {mode==='grid'&&<label className="cover-size">{t('Размер обложек')}
              <input type="range" min={135} max={240} step={5} value={coverSize}
                onChange={event=>setCoverSize(Number(event.target.value))}/>
            </label>}
            <label>{t('Умная коллекция')}<select value={smart} onChange={event=>setSmart(event.target.value)}>
              {(['','unplayed','stale','hidden','planned','playing','completed','paused']).map((id,i)=><option key={id} value={id}>
                {t(['Все игры','Ещё не запускал','Давно не играл','Скрытые игры','Планирую','Прохожу','Пройдено','Отложено'][i])}</option>)}
              {smartRules.map(rule=><option key={rule.name} value={'rule:'+rule.name}>{rule.name}</option>)}
            </select></label>
            <label>{t('Источник')}<select value={source} onChange={event=>setSource(event.target.value)}>
              <option value="">{t('Все источники')}</option>{[...new Set(data.games.map(game=>game.source))].map(item=><option key={item} value={item}>{t(item)}</option>)}
            </select></label>
            <button className="button" onClick={addSmartRule}>{t('Создать умную коллекцию')}</button>
            {smart.startsWith('rule:')&&<button className="button" onClick={removeSmartRule}>{t('Удалить умную коллекцию')}</button>}
            <button className="button" disabled={disabled} onClick={scan}><Search size={16}/>{t('Найти игры на ПК')}</button>
          </div>}
          {!ready?<div className="empty-state small" role="status"><LoaderCircle className="spin" size={23}/>{t('Загрузка библиотеки…')}</div>:
            !data.games.length?<div className="empty-state"><Gamepad2 size={37}/><h2>{t('Твоя коллекция начинается здесь')}</h2>
              <p>{t('Импортируй библиотеку из PlaySpace или найди установленные игры. Исходная библиотека сохранится.')}</p>
              <div className="empty-actions"><button className="button primary" disabled={disabled} onClick={scan}><Search size={17}/>{t('Найти игры')}</button>
                <button className="button" disabled={disabled||!data.legacyAvailable} onClick={importGames}>{t('Импорт из PlaySpace')}</button></div>
            </div>:visibleGames.length?<div className={`games-grid ${mode==='list'?'rows':''}`} style={{'--cover-width':coverWidth+'px'} as CSSProperties}>
              {visibleGames.slice(index*gamePageSize,(index+1)*gamePageSize).map(item=><GameCard key={item.id} game={item} rows={mode==='list'}
                disabled={disabled} onOpen={chooseGame} onLaunch={launch} onPin={pin} onSettings={gameSettings} onStore={openStore}/>)}
            </div>:<div className="empty-state small"><Search size={28}/><h2>{t('Ничего не найдено')}</h2><p>{t('Попробуй изменить поиск или фильтры.')}</p></div>}
          {maxPage>0&&<div className="library-pagination"><button className="button" aria-label={t('Предыдущая страница')} disabled={index===0}
            onClick={()=>setPageIndex(index-1)}><ChevronLeft size={16}/></button><span>{index+1} / {maxPage+1}</span>
            <button className="button" aria-label={t('Следующая страница')} disabled={index===maxPage}
              onClick={()=>setPageIndex(index+1)}><ChevronRight size={16}/></button></div>}
          <div className="library-footer-actions"><button className="button" disabled={disabled} onClick={scan}>{t('Обновить библиотеку')}</button>
            {data.tools.filter(item=>libraryTools.includes(item.id)).slice(0,2).map(item=><button className="button" key={item.id}
              onClick={()=>tool(item.id)}>{t(item.title)}</button>)}</div>
          {desktop&&data.games.some(item=>!item.hidden&&isInstalled(item))&&<EveningPicks games={data.games} busy={!!busy}
            allowCatalogue={enabled('recommendations')} onLaunch={target=>{setSelected(target.id);launch(target);}}/>}
          {prefs.MemeQuotes!==false&&enabled('quotes')&&<Quotes/>}
        </>}
        {page==='recommendations'&&!toolOpen&&<>
          <div className="toolbar"><select aria-label={t('Жанр')} value={genre} onChange={event=>{setGenre(event.target.value);setLimit(24);}}>
            <option value="">{t('Все жанры')}</option>{genres.map(item=><option key={item} value={item}>{t(item)}</option>)}</select>
            <span>{countGames(recommended.length)}</span>
            <button className="button" disabled={disabled} onClick={()=>void run('Открыто окно каталога',async()=>setCatalogue(await request('recommendations',{refresh:true})))}>
              {t('Полный каталог')}<ArrowUpRight size={15}/></button>
          </div>
          <div className="recommendation-grid">{recommended.slice(0,limit).map(item=><button key={item.id} className="recommendation"
            onClick={()=>storeDetails(item)}><div className="poster"><Artwork id={item.id} name={item.name} portrait/></div>
            <strong>{item.name}</strong><span>{item.categories.map(t).join(' · ')}</span></button>)}</div>
          {recommended.length>limit&&<button className="button load-more" onClick={()=>setLimit(limit+24)}>{t('Показать ещё')}</button>}
          {!recommended.length&&!busy&&<div className="empty-state small"><Compass size={30}/><h2>{t('Ничего не найдено')}</h2></div>}
        </>}
        {!toolOpen&&!['library','recommendations','performance','doctor'].includes(page)&&
          <div className="tools-grid">{data.tools.filter(item=>belongs(page,item)).map(item=><ToolCard key={item.id} tool={item}
            disabled={disabled||item.requiresGame&&!game} onOpen={()=>tool(item.id)}/>)}
          {!data.tools.length&&<div className="empty-state small"><Monitor size={28}/>{t('Инструменты доступны в приложении')}</div>}</div>}
      </main>
      </UpdateProvider>
      <footer className="statusbar"><span>{busy?<LoaderCircle size={12} className="spin"/>:<span className="status-dot"/>}
        {busy||t(prefs.OfflineMode?'Офлайн-режим':page==='library'?'Библиотека готова':'Готово')}</span><span>{countGames(data.games.length)} · PlaySpace {version}</span></footer>
    </div>
    {details&&<div className="modal-shade" onClick={()=>setDetails(null)}><section className="store-modal" role="dialog" aria-modal="true"
      aria-label={details.name} onClick={event=>event.stopPropagation()}>
      <button className="modal-close" aria-label={t('Закрыть')} onClick={()=>setDetails(null)}><X/></button>
      <div className="store-art"><Artwork id={details.id} name={details.name}/></div><div className="store-body">
        <h2>{details.name}</h2><p>{t(details.description)}</p><div className="tags">{details.genres.map(item=><span key={item}>{item}</span>)}</div>
        <button className="button primary" onClick={()=>void run('Открытие Steam',()=>request('open_store',{id:details.id}))}>{t('Открыть в Steam')}<ArrowUpRight size={16}/></button>
      </div>
    </section></div>}
  </div>;
}

function ToolCard({tool,disabled,onOpen}:{tool:Tool;disabled:boolean;onOpen:()=>void}){
  const Icon=tool.id==='network'?Network:tool.id==='mods'?Wrench:tool.id==='sounds'?Volume2:tool.id==='admin'?ShieldCheck:tool.id==='saves'?FolderOpen:Settings2;
  return <button className="tool-card" disabled={disabled} onClick={onOpen}><span className="tool-icon"><Icon size={20}/></span>
    <span className="tool-text"><strong>{t(tool.title)}</strong><span>{t(tool.description)}</span></span><ArrowUpRight size={17}/></button>;
}
