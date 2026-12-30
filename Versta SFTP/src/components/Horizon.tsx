import { useEffect, useState } from 'react';
import './Horizon.css';

function localPeriod() {
  const hour = new Date().getHours();
  if (hour >= 6 && hour < 11) return 'morning';
  if (hour >= 11 && hour < 17) return 'day';
  if (hour >= 17 && hour < 22) return 'evening';
  return 'night';
}

export function Horizon() {
  const [period, setPeriod] = useState(localPeriod);
  useEffect(() => {
    const update = () => setPeriod(localPeriod());
    const timer = window.setInterval(update, 60_000);
    window.addEventListener('focus', update);
    document.addEventListener('visibilitychange', update);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener('focus', update);
      document.removeEventListener('visibilitychange', update);
    };
  }, []);

  return (
    <div className="horizon" data-period={period} aria-hidden="true">
      <div className="horizon-sky">
        <div className="horizon-stars" />
        <div className="horizon-light" />
        <div className="horizon-ridge" />
      </div>
    </div>
  );
}
