import { playerLevel } from '../core/economy';
import { claimGift, claimQuest, countQuest, giftStatus, newTitle, questsFor, towerFloorPay, type GiftReward, type QuestNeed, type QuestStat } from '../core/progression';
import { progress } from './settings';
import { createStore } from './store';
import { buyFreeBag, wallet } from './wallet';

/**
 * The daily loop on this device: today's quests (kept in the wallet, so Steam Cloud carries
 * them), the playtime gifts of this session, Tower floor pay and level-up news. The rules are in
 * core/progression.ts; this file only connects them to the stores.
 */

/** The parts of the game this build has, for the quest draw. */
export const QUEST_PARTS: QuestNeed[] = [];

const today = () => Math.floor(Date.now() / 86400000);

function seed(): number {
  const w = wallet.get();
  if (w.questSeed !== undefined) return w.questSeed;
  const s = (crypto.getRandomValues(new Uint32Array(1))[0] % 100000) + 1;
  wallet.set({ questSeed: s });
  return s;
}

/** Today's quests (drawn on the first look of the day). */
export function todaysQuests() {
  const w = wallet.get();
  const q = questsFor(w.quests, today(), seed(), QUEST_PARTS);
  if (q !== w.quests) wallet.set({ quests: q });
  return q;
}

/** Count something toward today's quests. */
export function quest(stat: QuestStat, amount = 1, key?: string) {
  const q = todaysQuests();
  const next = countQuest(q, stat, amount, key);
  if (next !== q) wallet.set({ quests: next });
}

export function claimQuestCoins(id: string): { ok: true; coins: number } | { ok: false; why: string } {
  const r = claimQuest(todaysQuests(), id, today());
  if (!r.ok) return r;
  wallet.set((w) => ({ quests: r.quests, coins: w.coins + r.coins }));
  news.push({ kind: 'coins', title: `Quest done: +${r.coins}`, coins: r.coins });
  return { ok: true, coins: r.coins };
}

// ---- Playtime gifts (this session only) -----------------------------------------------------------
const GIFT_KEY = 'ringer3d.gifts.v1';
const startedAt = (() => {
  try {
    const raw = sessionStorage.getItem(GIFT_KEY);
    if (raw) return (JSON.parse(raw) as { at: number }).at;
  } catch {
    /* no session storage */
  }
  return Date.now();
})();

export const gifts = createStore<{ opened: number[] }>(
  (() => {
    try {
      const raw = sessionStorage.getItem(GIFT_KEY);
      if (raw) return { opened: (JSON.parse(raw) as { opened: number[] }).opened ?? [] };
    } catch {
      /* no session storage */
    }
    return { opened: [] };
  })(),
);
gifts.subscribe(() => {
  try {
    sessionStorage.setItem(GIFT_KEY, JSON.stringify({ at: startedAt, opened: gifts.get().opened }));
  } catch {
    /* no session storage */
  }
});

/** Seconds since this session started. */
export const sessionSeconds = () => (Date.now() - startedAt) / 1000;

export function giftList() {
  return giftStatus(sessionSeconds(), gifts.get().opened);
}

export function openGift(index: number): { ok: true; reward: GiftReward; coins?: number; marble?: string } | { ok: false; why: string } {
  const r = claimGift(sessionSeconds(), gifts.get().opened, index);
  if (!r.ok) return r;
  gifts.set({ opened: r.opened });
  if (r.reward === 'bag') {
    const bag = buyFreeBag();
    if (bag.ok) {
      quest('bags');
      return { ok: true, reward: 'bag', marble: bag.marble.id };
    }
    // A full collection: the bag's price in coins instead.
    wallet.set((w) => ({ coins: w.coins + 300 }));
    return { ok: true, reward: 'bag', coins: 300 };
  }
  const coins = r.reward;
  wallet.set((w) => ({ coins: w.coins + coins }));
  return { ok: true, reward: coins, coins };
}

// ---- Tower floor pay ------------------------------------------------------------------------------

/** Pay a Tower floor the first time this fighter clears it; call before progress records it. */
export function payTowerFloor(fighterId: string, stage: number): number {
  const coins = towerFloorPay(stage, progress.get().best[fighterId] ?? 0);
  if (coins > 0) wallet.set((w) => ({ coins: w.coins + coins }));
  return coins;
}

// ---- News: level-ups, titles and other moments the menus celebrate --------------------------------
export interface NewsItem {
  kind: 'level' | 'coins' | 'streak' | 'milestone';
  title: string;
  sub?: string;
  coins?: number;
}

export const newsStore = createStore<{ queue: NewsItem[] }>({ queue: [] });
export const news = {
  push(n: NewsItem) {
    newsStore.set((s) => ({ queue: [...s.queue, n].slice(-6) }));
  },
  shown() {
    newsStore.set((s) => ({ queue: s.queue.slice(1) }));
  },
};

let lastLevel = playerLevel(progress.get().stats).level;
progress.subscribe(() => {
  const lv = playerLevel(progress.get().stats).level;
  if (lv > lastLevel) {
    const t = newTitle(lastLevel, lv);
    news.push({ kind: 'level', title: `Level ${lv}!`, sub: t ? `New title: ${t}` : undefined });
  }
  lastLevel = lv;
});
