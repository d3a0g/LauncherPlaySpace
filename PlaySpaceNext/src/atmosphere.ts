export const themes = ['classic','winter','new-year','christmas','spring','summer','autumn','halloween','easter','space','anniversary'] as const;
export type Theme = typeof themes[number];
export type Holiday = 'new-year'|'christmas'|'halloween'|'easter'|'space'|'anniversary';
export type Season = 'winter'|'spring'|'summer'|'autumn';
export type Quality = 'off'|'minimal'|'balanced'|'high'|'auto';
export type Density = 'off'|'low'|'medium'|'high';
export type Region = 'western'|'orthodox';
export interface DateRange { start: string; end: string }
export interface CalendarRule extends DateRange { theme: Exclude<Theme,'classic'>; year?:number; region?:Region; priority:number }
export interface AtmospherePreferences {
  theme: Theme|'auto'; quality: Quality; particles:Density; light:number;
  motion:boolean; backgrounds:boolean; garlands:boolean; decorations:boolean; greetings:boolean;
  banner:boolean; countdown:boolean; pauseInGame:boolean; region:Region; hemisphere:'north'|'south';
  newYear:DateRange|null; disabledHolidays:Holiday[];
}
export const holidays:readonly Holiday[]=['new-year','christmas','halloween','easter','space','anniversary'];
export const themeNames:Record<Theme|'auto',string>={
  auto:'По сезону',classic:'Стандартная',winter:'Зима','new-year':'Новый год',christmas:'Рождество',
  spring:'Весна',summer:'Лето',autumn:'Осень',halloween:'Хэллоуин',easter:'Пасха',
  space:'День космонавтики',anniversary:'День рождения PlaySpace',
};
export const defaultNewYear:DateRange={start:'12-01',end:'01-06'};
export const defaultAtmosphere:AtmospherePreferences={
  theme:'auto',quality:'auto',particles:'medium',light:55,motion:true,backgrounds:true,
  garlands:true,decorations:true,greetings:true,banner:true,countdown:false,pauseInGame:true,
  region:'orthodox',hemisphere:'north',newYear:null,disabledHolidays:[],
};
export const isTheme=(value:unknown):value is Theme=>themes.some(theme=>theme===value);
export function validMonthDay(value:unknown):value is string {
  if(typeof value!=='string'||!/^\d{2}-\d{2}$/.test(value))return false;
  const [month,day]=value.split('-').map(Number);
  const date=new Date(2000,month-1,day);
  return month===date.getMonth()+1&&day===date.getDate();
}
function range(value:unknown):DateRange|null {
  if (!value||typeof value!=='object')return null;
  const {start,end}=value as DateRange;
  return validMonthDay(start)&&validMonthDay(end)?{start,end}:null;
}
export function readAtmosphere(prefs:Record<string,unknown>):AtmospherePreferences {
  const values=prefs.Atmosphere && typeof prefs.Atmosphere==='object'?prefs.Atmosphere as Partial<AtmospherePreferences>:{};
  const legacy=prefs.SeasonalTheme==='winter'?'new-year':prefs.SeasonalTheme==='classic'?'classic':'auto';
  const fallback={...defaultAtmosphere,theme:legacy,banner:prefs.HomeBanner!==false} as AtmospherePreferences;
  const result={...fallback};
  result.theme=isTheme(values.theme)||values.theme==='auto'?values.theme:fallback.theme;
  if (values.quality && ['auto','off','minimal','balanced','high'].includes(values.quality)) result.quality=values.quality;
  if (values.particles && ['off','low','medium','high'].includes(values.particles)) result.particles=values.particles;
  if (typeof values.light==='number' && Number.isInteger(values.light) && values.light>=0 && values.light<=100) result.light=values.light;
  for (const key of ['motion','backgrounds','garlands','decorations','greetings','banner','countdown','pauseInGame'] as const) {
    if(typeof values[key]==='boolean')result[key]=values[key];
  }
  if(values.region==='western'||values.region==='orthodox')result.region=values.region;
  if(values.hemisphere==='north'||values.hemisphere==='south')result.hemisphere=values.hemisphere;
  result.newYear=range(values.newYear);
  result.disabledHolidays=Array.isArray(values.disabledHolidays)?holidays.filter(theme=>values.disabledHolidays!.includes(theme)):[];
  return result;
}
const localDay=(today:Date)=>String(today.getMonth()+1).padStart(2,'0')+'-'+String(today.getDate()).padStart(2,'0');
export function inDateRange(today:Date,rule:DateRange&{year?:number}):boolean {
  const day=localDay(today);
  const wraps=rule.start>rule.end;
  const anchor=today.getFullYear()-(wraps&&day<=rule.end?1:0);
  return (rule.year===undefined||rule.year===anchor)&&(wraps?day>=rule.start||day<=rule.end:day>=rule.start&&day<=rule.end);
}
export function easterDate(year:number, region:Region):Date {
  const a=year%19;
  if(region==='orthodox'){
    const d=(19*a+15)%30;
    const e=(2*(year%4)+4*(year%7)-d+34)%7;
    const offset=Math.floor(year/100)-Math.floor(year/400)-2;
    return new Date(year,2,22+d+e+offset);
  }
  const b=Math.floor(year/100),c=year%100,d=Math.floor(b/4),e=b%4;
  const f=Math.floor((b+8)/25),g=Math.floor((b-f+1)/3);
  const h=(19*a+b-d-g+15)%30,i=Math.floor(c/4),k=c%4;
  const l=(32+2*e+2*i-h-k)%7,m=Math.floor((a+11*h+22*l)/451);
  const date=h+l-7*m+114;
  return new Date(year,Math.floor(date/31)-1,date%31+1);
}
export function resolveTheme(settings:AtmospherePreferences,today:Date,rules:readonly CalendarRule[]=[],preview?:Theme):Theme {
  if(preview)return preview;
  if(settings.theme!=='auto')return settings.theme;
  const builtin:CalendarRule[]=[
    {theme:'new-year',...defaultNewYear,priority:40},
    {theme:'christmas',start:'12-24',end:'12-26',region:'western',priority:60},
    {theme:'christmas',start:'01-07',end:'01-08',region:'orthodox',priority:60},
    {theme:'space',start:'04-12',end:'04-12',priority:30},
    {theme:'halloween',start:'10-30',end:'10-31',priority:30},
  ];
  const easter=localDay(easterDate(today.getFullYear(),settings.region));
  builtin.push({theme:'easter',start:easter,end:easter,priority:30});
  const candidates=[...rules,...builtin].filter(rule=>!(settings.newYear&&rule.theme==='new-year')&&
    (!rule.region||rule.region===settings.region)&&inDateRange(today,rule));
  if(settings.newYear&&inDateRange(today,settings.newYear))candidates.push({theme:'new-year',...settings.newYear,priority:40});
  const allowed=(rule:CalendarRule)=>!settings.disabledHolidays.some(theme=>theme===rule.theme);
  const ranked=candidates.filter(allowed).sort((a,b)=>b.priority-a.priority);
  const holiday=ranked.find(rule=>holidays.some(theme=>theme===rule.theme));
  if(holiday)return holiday.theme;
  if(ranked.length)return ranked[0].theme;
  const month=today.getMonth();
  const season=settings.hemisphere==='south'?(month+6)%12:month;
  return season<2||season===11?'winter':season<5?'spring':season<8?'summer':'autumn';
}
export function greetingPhase(today:Date) {
  return inDateRange(today,{start:'12-30',end:'01-05'})?(today.getMonth()===11?'before':'after'):null;
}
export function secondsToNewYear(today:Date) {
  return Math.max(0,Math.ceil((new Date(today.getFullYear()+1,0,1).getTime()-today.getTime())/1000));
}
export function effectsQuality(preference:Quality,canAnimate:boolean,measured:Quality):Exclude<Quality,'auto'> {
  if(preference==='off')return 'off';
  if(!canAnimate)return 'minimal';
  return preference==='auto'?(measured==='auto'?'minimal':measured):preference;
}
