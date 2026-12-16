import { useEffect, useState, type CSSProperties } from 'react';
import { questDef, questsReady } from '../core/progression';
import { claimQuestCoins, giftList, gifts, news, newsStore, openGift, todaysQuests } from '../game/retention';
import { wallet } from '../game/wallet';
import { uiSound } from '../render/uiSounds';
import { tap } from './components';
import './today.css';

/** Ticks once a second while mounted (gift countdowns). */
function useSecond() {
  const [, set] = useState(0);
  useEffect(() => {
    const t = setInterval(() => set((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, []);
}

const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;

/** Today's three quests with their progress and claim buttons. */
export function QuestsSection({ say }: { say: (s: string) => void }) {
  wallet.use((w) => w.quests);
  const q = todaysQuests();
  return (
    <section className="quests" id="today">
      <div className="daily-head">
        <h3>Daily quests</h3>
        <small>New quests every day</small>
      </div>
      <ul className="quest-list">
        {q.list.map((e) => {
          const d = questDef(e.id);
          if (!d) return null;
          const done = e.progress >= d.goal;
          return (
            <li key={e.id} className={`quest${e.claimed ? ' claimed' : done ? ' done' : ''}`}>
              <span className="quest-text">
                <b>{d.text}</b>
                <span className="ach-bar" style={{ '--p': Math.min(1, e.progress / d.goal) } as CSSProperties} aria-label={`${e.progress} of ${d.goal}`}>
                  <i />
                </span>
              </span>
              <span className="quest-pay">
                <span className="coin" aria-hidden />
                {d.reward}
              </span>
              <button
                className={done && !e.claimed ? 'btn small primary' : 'btn small'}
                disabled={!done || e.claimed}
                onClick={() => {
                  tap();
                  const r = claimQuestCoins(e.id);
                  if (r.ok) uiSound('coinFly');
                  say(r.ok ? `Quest done: +${r.coins} coins` : r.why);
                }}
              >
                {e.claimed ? '✓' : done ? 'Claim' : `${e.progress}/${d.goal}`}
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** The six playtime gifts of this session. */
export function GiftsSection({ say, onMarble }: { say: (s: string) => void; onMarble: (id: string) => void }) {
  useSecond();
  gifts.use((g) => g.opened);
  const list = giftList();
  return (
    <section className="gifts">
      <div className="daily-head">
        <h3>Playtime gifts</h3>
        <small>Six gifts in your first hour of play; the last is a free Marble Bag</small>
      </div>
      <ol className="gift-strip">
        {list.map((g) => {
          const ready = !g.claimed && g.left === 0;
          return (
            <li key={g.index}>
              <button
                className={`gift${g.claimed ? ' opened' : ready ? ' ready' : ''}${g.reward === 'bag' ? ' big' : ''}`}
                disabled={!ready}
                aria-label={`Gift ${g.index + 1}: ${g.reward === 'bag' ? 'a Marble Bag' : `${g.reward} coins`}, ${g.claimed ? 'opened' : ready ? 'ready' : `in ${clock(g.left)}`}`}
                onClick={() => {
                  tap();
                  const r = openGift(g.index);
                  if (!r.ok) return say(r.why);
                  uiSound(r.marble ? 'whoosh' : 'coinFly');
                  if (r.marble) onMarble(r.marble);
                  say(r.marble ? 'A free Marble Bag!' : `+${r.coins} coins`);
                }}
              >
                <span className="gift-box" aria-hidden>
                  {g.claimed ? '✓' : '🎁'}
                </span>
                <b>{g.reward === 'bag' ? 'Bag' : g.reward}</b>
                <small>{g.claimed ? 'Opened' : ready ? 'Open!' : clock(g.left)}</small>
              </button>
            </li>
          );
        })}
      </ol>
    </section>
  );
}

/** The menu's "Today" card: quests ready to claim and the next gift. */
export function TodayCard({ onOpen }: { onOpen: () => void }) {
  useSecond();
  wallet.use((w) => w.quests);
  gifts.use((g) => g.opened);
  const q = todaysQuests();
  const ready = questsReady(q);
  const done = q.list.filter((e) => e.claimed).length;
  const next = giftList().find((g) => !g.claimed);
  const giftReady = !!next && next.left === 0;
  return (
    <button
      className={`today-card${ready || giftReady ? ' ready' : ''}`}
      onClick={() => {
        tap();
        onOpen();
      }}
    >
      <span className="today-icon" aria-hidden>
        📜
      </span>
      <span>
        <b>Today</b>
        <small>
          Quests {done}/{q.list.length}
          {ready ? ` · ${ready} to claim` : ''}
          {next ? (giftReady ? ' · a gift is ready!' : ` · next gift ${clock(next.left)}`) : ''}
        </small>
      </span>
      {(ready > 0 || giftReady) && (
        <span className="badge" aria-hidden>
          !
        </span>
      )}
    </button>
  );
}

/** Level-ups, titles and other personal milestones: one pop-up at a time over any screen. */
export function NewsToast() {
  const next = newsStore.use((s) => s.queue[0]);
  useEffect(() => {
    if (!next) return;
    if (next.kind === 'level') uiSound('levelUp');
    else if (next.kind === 'streak' || next.kind === 'milestone') uiSound('fanfare');
    const t = setTimeout(() => news.shown(), next.kind === 'level' ? 4200 : 3000);
    return () => clearTimeout(t);
  }, [next]);
  if (!next) return null;
  return (
    <div className={`ach-toast news-toast ${next.kind}`} role="status">
      <span className="ach-icon" aria-hidden>
        {next.kind === 'level' ? '⬆' : next.kind === 'streak' ? '🔥' : '★'}
      </span>
      <span>
        <small>{next.kind === 'level' ? 'Level up' : next.kind === 'streak' ? 'On a roll' : 'Nice'}</small>
        <b>{next.title}</b>
        {next.sub && <small>{next.sub}</small>}
      </span>
    </div>
  );
}
