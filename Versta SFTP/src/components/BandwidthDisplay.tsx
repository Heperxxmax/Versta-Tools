import { useEffect, useState } from 'react';
import { formatSpeed } from '../utils/format';
import { IconDown, IconUp } from './icons';

export function BandwidthDisplay() {
  const [speeds, setSpeeds] = useState({ up: formatSpeed(0), down: formatSpeed(0) });

  useEffect(() => {
    const cumulative = { up: 0, down: 0 };
    const lastKnown = new Map<string, number>();
    let sample = { up: 0, down: 0, time: performance.now() };
    const unsubscribe = window.sftpApi.onTransferProgress((progress) => {
      const previous = lastKnown.get(progress.id) ?? 0;
      const delta = progress.bytesTransferred - previous;
      if (delta > 0) cumulative[progress.direction === 'upload' ? 'up' : 'down'] += delta;
      if (progress.done) lastKnown.delete(progress.id);
      else lastKnown.set(progress.id, progress.bytesTransferred);
    });
    const timer = setInterval(() => {
      const now = performance.now();
      const elapsed = (now - sample.time) / 1000;
      if (elapsed <= 0) return;
      const up = formatSpeed((cumulative.up - sample.up) / elapsed);
      const down = formatSpeed((cumulative.down - sample.down) / elapsed);
      setSpeeds((current) => current.up === up && current.down === down ? current : { up, down });
      sample = { up: cumulative.up, down: cumulative.down, time: now };
    }, 800);
    return () => {
      unsubscribe();
      clearInterval(timer);
    };
  }, []);

  return (
    <div className="bandwidth-group">
      <div className="bandwidth-item up">
        <IconUp size={13} />
        <span className="bandwidth-value">{speeds.up}</span>
      </div>
      <div className="bandwidth-item down">
        <IconDown size={13} />
        <span className="bandwidth-value">{speeds.down}</span>
      </div>
    </div>
  );
}
