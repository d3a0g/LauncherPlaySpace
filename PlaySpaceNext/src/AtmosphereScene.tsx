import {memo, useEffect, useRef, useState, type CSSProperties} from 'react';
import {ArrowRight, ChevronDown, ChevronUp, Snowflake, Sparkles} from 'lucide-react';
import {t} from './i18n';
import {listen} from '@tauri-apps/api/event';
import {desktop,request} from './api';
import {effectsQuality, greetingPhase, secondsToNewYear, themeNames, type AtmospherePreferences, type Quality, type Theme} from './atmosphere';

const directory='/atmosphere/';
const winter=directory+'winter-landscape.webp';
const festivalBanner=directory+'new-year-banner.webp';

const rooms:Record<Theme,string|undefined>={
  classic:undefined,winter,'new-year':directory+'christmas-room.webp',christmas:directory+'christmas-room.webp',
  spring:directory+'spring-landscape.webp',summer:directory+'summer-landscape.webp',autumn:directory+'autumn-landscape.webp',
  halloween:directory+'halloween-landscape.webp',easter:directory+'easter-landscape.webp',
  space:directory+'space-landscape.webp',anniversary:directory+'anniversary-landscape.webp'
};
export interface DesignArt {background?:string;banner?:string;decoration?:string;accent?:string;light?:number;density?:number;
  variant?:'compact'|'wide';headline?:string;description?:string}
const festive=(theme:Theme)=>theme==='new-year'||theme==='christmas';

export function useCalendarDate(){
  const [date,setDate]=useState(()=>new Date());
  useEffect(()=>{
    const update=()=>{if(!document.hidden){const now=new Date();setDate(old=>old.toDateString()===now.toDateString()?old:now);}};
    const timer=setInterval(update,30000);
    window.addEventListener('focus',update);
    document.addEventListener('visibilitychange',update);
    return ()=>{clearInterval(timer);window.removeEventListener('focus',update);document.removeEventListener('visibilitychange',update);};
  },[]);
  return date;
}
export function useMotionSafety() {
  const media=()=>matchMedia('(prefers-reduced-motion: reduce)');
  const [reduced,setReduced]=useState(()=>media().matches);
  const [visible,setVisible]=useState(()=>!document.hidden);
  const [nativeVisible,setNativeVisible]=useState(true);
  useEffect(()=>{
    const query=media();
    const update=()=>setReduced(query.matches);
    const visibility=()=>setVisible(!document.hidden);
    query.addEventListener('change',update);
    document.addEventListener('visibilitychange',visibility);
    return ()=>{query.removeEventListener('change',update);document.removeEventListener('visibilitychange',visibility);};
  },[]);
  useEffect(()=>{
    if(!desktop)return;
    let mounted=true,received=false;
    const subscription=listen<boolean>('playspace-window-visible',event=>{
      received=true;
      if(mounted)setNativeVisible(event.payload);
    });
    void subscription.then(()=>request<{visible:boolean}>('window_action',{action:'state'}))
      .then(state=>{if(mounted&&!received)setNativeVisible(state.visible);}).catch(()=>{});
    return ()=>{mounted=false;void subscription.then(stop=>stop()).catch(()=>{});};
  },[]);
  return {reduced,visible:visible&&nativeVisible};
}

function useMeasuredQuality(enabled:boolean){
  const [quality,setQuality]=useState<Quality>('auto');
  useEffect(()=>{
    if(!enabled||quality!=='auto')return;
    const memory=(navigator as Navigator&{deviceMemory?:number}).deviceMemory;
    if((navigator.hardwareConcurrency||4)<4||(memory!==undefined&&memory<4)){setQuality('minimal');return;}
    let id=0,frames=0,misses=0,last=0;
    function frame(time:number){
      if(last){frames++;if(time-last>27)misses++;}
      last=time;
      if(frames>=34){setQuality(misses>6?'minimal':'balanced');return;}
      id=requestAnimationFrame(frame);
    }
    const timer=setTimeout(()=>{id=requestAnimationFrame(frame);},500);
    return ()=>{clearTimeout(timer);cancelAnimationFrame(id);};
  },[enabled,quality]);
  return quality;
}
type ParticleKind='snow'|'petal'|'firefly'|'leaf'|'rain'|'star';
function kind(theme:Theme):ParticleKind{
  if(theme==='spring'||theme==='easter')return 'petal';
  if(theme==='summer')return 'firefly';
  if(theme==='autumn'||theme==='halloween')return 'leaf';
  if(theme==='space'||theme==='anniversary')return 'star';
  return 'snow';
}
const colors:Record<ParticleKind,string>={snow:'#e7f2ff',petal:'#ffc9df',firefly:'#ffd48a',leaf:'#f2a660',rain:'#8eb7d5',star:'#c4b8ff'};

const Particles=memo(function Particles({theme,count,high}:{theme:Theme;count:number;high:boolean}){
  const ref=useRef<HTMLCanvasElement>(null);
  useEffect(()=>{
    const canvas=ref.current,context=canvas?.getContext('2d',{alpha:true});
    if(!canvas||!context)return;
    const mode=kind(theme);
    const points=Array.from({length:count},(_,i)=>({
      x:Math.random(),y:Math.random(),speed:.35+(i%3)*.65,radius:.8+(i%3)*.75,
      phase:Math.random()*Math.PI*2,style:i%7===0&&(mode==='leaf'||mode==='petal')?'rain' as const:mode
    }));
    const surface=canvas,ctx=context;
    let width=1,height=1,timer=0,id=0,start=0,last=0;
    const resize=()=>{
      const aspect=surface.clientWidth/Math.max(1,surface.clientHeight);
      width=Math.min(surface.clientWidth,Math.round(Math.sqrt(1050000*aspect)));
      height=Math.min(surface.clientHeight,Math.round(width/Math.max(.1,aspect)));
      surface.width=Math.max(1,width);
      surface.height=Math.max(1,height);
    };
    const observer=new ResizeObserver(resize);
    observer.observe(surface);
    resize();
    function draw(now:number){
      if(!start)start=now;
      const dt=Math.min(.09,(now-(last||now))/1000);
      last=now;
      const time=(now-start)/1000;
      ctx.clearRect(0,0,width,height);
      for(const point of points){
        const {style,radius,phase,speed}=point;
        const floating=style==='firefly'||style==='star';
        point.y=(point.y+dt*(floating?.003:style==='rain'?.19:.019)*speed)%1;
        const x=point.x*width+Math.sin(time*.58+phase)*12*speed;
        const y=point.y*height;
        ctx.globalAlpha=floating?.24+(1+Math.sin(time*1.1+phase))*.23:.22+speed*.28;
        ctx.fillStyle=colors[style];
        if(style==='rain'){ctx.fillRect(x,y,1,6+speed*3);continue;}
        ctx.beginPath();
        ctx.ellipse(x,y,radius*(style==='petal'||style==='leaf'?1.65:1),radius,time*.42+phase,0,Math.PI*2);
        ctx.fill();
      }
      timer=window.setTimeout(()=>{id=requestAnimationFrame(draw);},high?27:40);
    }
    id=requestAnimationFrame(draw);
    return ()=>{observer.disconnect();clearTimeout(timer);cancelAnimationFrame(id);};
  },[theme,count,high]);
  return <canvas className="atmosphere-particles" aria-hidden="true" ref={ref}/>;
});

export function Atmosphere({theme, options, motion, paused, art}:{theme:Theme;options:AtmospherePreferences;motion:boolean;paused:boolean;art?:DesignArt}){
  const canAnimate=motion&&!paused;
  const measured=useMeasuredQuality(options.quality==='auto'&&theme!=='classic'&&canAnimate);
  const quality=effectsQuality(options.quality,canAnimate,measured);
  const animated=quality==='high'||quality==='balanced';
  const ornaments=options.decorations&&options.garlands;
  const isFestive=festive(theme);
  const backdrop=options.backgrounds&&(isFestive&&!ornaments?winter:art?.background??rooms[theme]);
  const decoration=options.decorations&&(art?.decoration??(isFestive&&options.garlands?directory+'fir-garland.webp':undefined));
  const resting=paused||!canAnimate;
  const count=Math.max(0,Math.min(54,Math.round((quality==='high'?34:21)*(options.particles==='low'?.55:options.particles==='high'?1.5:1)*(art?.density??100)/100)));
  if(theme==='classic'&&!art?.background||quality==='off')return null;
  const intensity=options.light/100*(art?.light??100)/100;
  return <div className="atmosphere-scene" data-quality={quality} data-paused={resting}
    style={{'--scene-light':intensity} as CSSProperties} aria-hidden="true">
    {backdrop&&<img key={backdrop} className="atmosphere-background" src={backdrop} alt="" decoding="async"/>}
    <div className="atmosphere-light"/>
    {decoration&&<img className="atmosphere-garland" src={decoration} alt="" decoding="async"/>}
    {animated&&options.decorations&&options.particles!=='off'&&count>0&&<Particles theme={theme} count={count} high={quality==='high'}/>}
  </div>;
}

function Countdown({active}:{active:boolean}){
  const [now,setNow]=useState(()=>new Date());
  useEffect(()=>{
    if(!active)return;
    setNow(new Date());
    const timer=setInterval(()=>setNow(new Date()),1000);
    return ()=>clearInterval(timer);
  },[active]);
  if(now.getMonth()!==11)return null;
  const seconds=secondsToNewYear(now);
  const days=Math.floor(seconds/86400);
  const hh=Math.floor(seconds/3600)%24,mm=Math.floor(seconds/60)%60,ss=seconds%60;
  const fmt=(n:number)=>String(n).padStart(2,'0');
  return <time className="season-countdown">{t('До Нового года')} · {days} {t('дн.')} {fmt(hh)}:{fmt(mm)}:{fmt(ss)}</time>;
}
export function AtmosphereBanner({theme,date,options,active,art,onSettings}:{theme:Theme;date:Date;options:AtmospherePreferences;
  active:boolean;art?:DesignArt;onSettings:()=>void}){
  const [folded,setFolded]=useState(()=>localStorage.getItem('playspace.banner-folded')==='1');
  const phase=options.greetings&&festive(theme)?greetingPhase(date):null;
  const heading=phase==='before'?t('С наступающим Новым годом!'):phase==='after'?t('С Новым годом!'):
    art?.headline??(theme==='new-year'?t('Новогодний сезон в PlaySpace'):t(themeNames[theme]));
  const description=phase?t('Спасибо, что вы с PlaySpace!'):art?.description??(theme==='new-year'?t('Праздничное оформление для ваших любимых игр.'):null);
  const artUrl=options.backgrounds&&(festive(theme)&&(!options.decorations||!options.garlands)?winter:art?.banner??(theme==='new-year'?festivalBanner:rooms[theme]));
  if(!options.banner||options.quality==='off'||theme==='classic'&&!art?.headline)return null;
  const Icon=festive(theme)||theme==='winter'?Snowflake:Sparkles;
  return <section className={`atmosphere-banner ${folded?'folded':''} ${art?.variant==='compact'?'banner-compact':''}`}
    aria-labelledby="atmosphere-banner-title">
    {!folded&&artUrl&&<img src={artUrl} className="atmosphere-banner-image" aria-hidden="true" alt="" decoding="async"/>}
    <div className="atmosphere-banner-copy">
      <h2 id="atmosphere-banner-title"><Icon size={19} aria-hidden="true"/>{heading}</h2>
      {!folded&&description&&<p>{description}</p>}
      {!folded&&<div className="atmosphere-banner-actions"><button className="button" onClick={onSettings}>{t('Настроить оформление')}<ArrowRight size={15}/></button>
        {options.countdown&&festive(theme)&&date.getMonth()===11&&<Countdown active={active}/>}</div>}
    </div>
    <button className="banner-fold" aria-label={t(folded?'Развернуть баннер':'Свернуть баннер')} aria-expanded={!folded}
      onClick={()=>{localStorage.setItem('playspace.banner-folded',folded?'0':'1');setFolded(!folded);}}>
      {folded?<ChevronDown size={18}/>:<ChevronUp size={18}/>}
    </button>
  </section>;
}
