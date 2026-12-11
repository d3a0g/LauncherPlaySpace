import {describe,expect,it} from 'vitest';
import {defaultAtmosphere, easterDate, effectsQuality, greetingPhase, inDateRange, readAtmosphere,
  resolveTheme, secondsToNewYear, validMonthDay, type CalendarRule} from './atmosphere';

const local=(year:number,month:number,day:number,hour=12)=>new Date(year,month-1,day,hour);
describe('Atmosphere calendar and migration',()=>{
  it('switches among the four seasons and uses February 29 in a leap year',()=>{
    for(const [month,day,expected] of [[2,29,'winter'],[3,1,'spring'],[5,31,'spring'],[6,1,'summer'],
      [8,31,'summer'],[9,1,'autumn'],[11,30,'autumn'],[12,1,'new-year']] as const){
      expect(resolveTheme(defaultAtmosphere,local(2028,month,day))).toBe(expected);
    }
    expect(resolveTheme({...defaultAtmosphere,hemisphere:'south'},local(2028,6,1))).toBe('winter');
  });
  it('keeps preferences from old profiles and validates corrupted values',()=>{
    expect(readAtmosphere({SeasonalTheme:'winter',HomeBanner:false})).toMatchObject({theme:'new-year',banner:false});
    expect(readAtmosphere({SeasonalTheme:'classic'}).theme).toBe('classic');
    expect(readAtmosphere({SeasonalTheme:'classic',Atmosphere:{theme:'autumn',particles:'invalid',light:200}}))
      .toMatchObject({theme:'autumn',particles:'medium',light:55});
  });
  it('resolves holiday dates, year-specific rules, manual preferences and preview',()=>{
    const rule:CalendarRule={theme:'anniversary',start:'12-29',end:'01-02',year:2026,priority:99};
    expect(inDateRange(local(2027,1,1),rule)).toBe(true);
    expect(inDateRange(local(2028,1,1),rule)).toBe(false);
    expect(resolveTheme(defaultAtmosphere,local(2027,1,1),[rule])).toBe('anniversary');
    expect(resolveTheme({...defaultAtmosphere,theme:'winter'},local(2027,1,1),[rule])).toBe('winter');
    expect(resolveTheme(defaultAtmosphere,local(2027,1,1),[rule],'summer')).toBe('summer');
    expect(resolveTheme({...defaultAtmosphere,disabledHolidays:['anniversary','new-year']},local(2027,1,1),[rule])).toBe('winter');
    expect(resolveTheme(defaultAtmosphere,local(2027,1,7))).toBe('christmas');
    expect(resolveTheme({...defaultAtmosphere,region:'western'},local(2026,12,25))).toBe('christmas');
    expect(resolveTheme({...defaultAtmosphere,newYear:{start:'12-20',end:'01-15'}},local(2027,1,15))).toBe('new-year');
  });
  it('shows the right greeting and restarts the local countdown for each year',()=>{
    expect(greetingPhase(local(2026,12,29))).toBeNull();
    expect(greetingPhase(local(2026,12,30))).toBe('before');
    expect(greetingPhase(local(2027,1,1))).toBe('after');
    expect(greetingPhase(local(2027,1,5))).toBe('after');
    expect(greetingPhase(local(2027,1,6))).toBeNull();
    expect(secondsToNewYear(new Date(2026,11,31,23,59,59))).toBe(1);
    expect(secondsToNewYear(local(2027,1,1,0))).toBe(365*86400);
  });
  it('calculates Easter for each region and year',()=>{
    expect(easterDate(2026,'western')).toEqual(new Date(2026,3,5));
    expect(easterDate(2026,'orthodox')).toEqual(new Date(2026,3,12));
    expect(easterDate(2027,'orthodox')).toEqual(new Date(2027,4,2));
    expect(validMonthDay('02-29')).toBe(true);
    expect(validMonthDay('02-30')).toBe(false);
  });
  it('caps animation quality while paused or respecting reduced motion',()=>{
    expect(effectsQuality('high',false,'balanced')).toBe('minimal');
    expect(effectsQuality('off',true,'balanced')).toBe('off');
    expect(effectsQuality('auto',true,'auto')).toBe('minimal');
    expect(effectsQuality('auto',true,'balanced')).toBe('balanced');
  });
});
