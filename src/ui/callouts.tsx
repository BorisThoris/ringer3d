import { useEffect, type CSSProperties } from 'react';
import { callouts } from '../game/callouts';
import { COACH_TIPS, coachDone, coachStore } from '../game/coach';
import './callouts.css';

/** A first-time tip with a bobbing hand; tap it or wait to dismiss. */
export function CoachCard() {
  const tip = coachStore.use((s) => s.tip);
  useEffect(() => {
    if (!tip) return;
    const t = setTimeout(coachDone, 7000);
    return () => clearTimeout(t);
  }, [tip]);
  if (!tip) return null;
  const t = COACH_TIPS[tip];
  return (
    <button key={tip} className="coach-card" onClick={coachDone} aria-live="polite">
      <span className="coach-icon" aria-hidden>
        {t.icon}
      </span>
      <span>{t.text}</span>
      <span className="coach-hand" aria-hidden>
        👆
      </span>
    </button>
  );
}

/** The words that pop over the table during a shot (game/callouts.ts). */
export function Callouts() {
  const list = callouts.use((s) => s.list);
  return (
    <div className="callouts" aria-hidden>
      {list.map((c) =>
        c.kind === 'flash' ? (
          <div key={c.id} className="screen-flash" />
        ) : (
          <span
            key={c.id}
            className={`callout ${c.kind}${c.x === undefined ? ' centre' : ''}`}
            style={{ left: c.x, top: c.y, '--cc': c.color ?? '#ffffff', '--tilt': `${((c.id * 37) % 15) - 7}deg` } as CSSProperties}
          >
            {c.text}
          </span>
        ),
      )}
    </div>
  );
}
