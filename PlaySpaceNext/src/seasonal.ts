import {useEffect, useState} from 'react';

export type SeasonalTheme = 'auto' | 'winter' | 'classic';

export function seasonalTheme(value: unknown): SeasonalTheme {
  return value === 'winter' || value === 'classic' ? value : 'auto';
}

export function winterEnabled(theme: SeasonalTheme, today: Date): boolean {
  const month = today.getMonth();
  const day = today.getDate();
  return theme === 'winter' ||
    (theme === 'auto' && (month === 11 || month === 0 || (month === 1 && day <= 28)));
}

export function newYearGreeting(today: Date): boolean {
  const month = today.getMonth();
  const day = today.getDate();
  return (month === 11 && day >= 30) || (month === 0 && day <= 5);
}

export function useSeasonalAppearance(theme: SeasonalTheme | null) {
  const [today, setToday] = useState(() => new Date());
  useEffect(() => {
    if (theme === 'classic' || theme === null) return;
    const update = () => {
      const current = new Date();
      setToday(previous => previous.toDateString() === current.toDateString() ? previous : current);
    };
    update();
    const timer = window.setInterval(update, 60_000);
    window.addEventListener('focus', update);
    document.addEventListener('visibilitychange', update);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener('focus', update);
      document.removeEventListener('visibilitychange', update);
    };
  }, [theme]);
  const winter = theme !== null && winterEnabled(theme, today);
  return {winter, greeting: winter && newYearGreeting(today)};
}
