import { Rng } from './rng';

/**
 * Daily quests, playtime gifts, Tower floor pay and level titles: the retention loop the Roblox
 * version grew (roblox/src/ServerScriptService/Server/Social.luau), as pure rules over plain
 * data so every platform keeps them in its own save (the wallet) and the tests can run them.
 * Days are UTC day numbers from the caller; randomness comes in as seeds.
 */

/** What a quest counts. `fields` counts distinct fields; the rest add up. */
export type QuestStat = 'played' | 'wins' | 'captured' | 'fields' | 'lawn' | 'bags' | 'races';

/** A part of the game a quest needs; a quest whose part isn't in this build is never drawn. */
export type QuestNeed = 'lobby' | 'race';

export interface QuestDef {
  id: string;
  text: string;
  stat: QuestStat;
  goal: number;
  reward: number;
  needs?: QuestNeed;
}

export const QUESTS: readonly QuestDef[] = [
  { id: 'play3', text: 'Play 3 games', stat: 'played', goal: 3, reward: 60 },
  { id: 'win1', text: 'Win a game', stat: 'wins', goal: 1, reward: 80 },
  { id: 'win3', text: 'Win 3 games', stat: 'wins', goal: 3, reward: 150 },
  { id: 'cap10', text: 'Knock out 10 marbles', stat: 'captured', goal: 10, reward: 70 },
  { id: 'cap25', text: 'Knock out 25 marbles', stat: 'captured', goal: 25, reward: 140 },
  { id: 'fields2', text: 'Play on 2 different fields', stat: 'fields', goal: 2, reward: 70 },
  { id: 'lawn10', text: 'Grab 10 coins on the park lawn', stat: 'lawn', goal: 10, reward: 40, needs: 'lobby' },
  { id: 'bag1', text: 'Open a Marble Bag', stat: 'bags', goal: 1, reward: 50 },
  { id: 'race1', text: 'Finish a race on Marble Mountain', stat: 'races', goal: 1, reward: 60, needs: 'race' },
  { id: 'race3', text: 'Finish 3 races on Marble Mountain', stat: 'races', goal: 3, reward: 120, needs: 'race' },
];

const BY_ID = new Map(QUESTS.map((q) => [q.id, q]));
export const questDef = (id: string) => BY_ID.get(id);

export interface QuestEntry {
  id: string;
  progress: number;
  claimed: boolean;
}

/** Today's quests as saved: the day they are for, the three drawn, the fields played today. */
export interface QuestState {
  day: number;
  list: QuestEntry[];
  fields: string[];
}

/**
 * Today's three quests, drawn the same way for the same player on the same day: the first is
 * always an easy one (play 3 or win 1) so every day starts with a quick win, the other two come
 * from the rest. `seed` is the player's own number (saved once), `have` the parts this build has.
 */
export function drawQuests(day: number, seed: number, have: readonly QuestNeed[]): QuestState {
  const rng = new Rng((Math.imul(day, 7919) + (seed % 100000)) >>> 0);
  const easy = rng.next() < 0.5 ? 'play3' : 'win1';
  const pool = QUESTS.filter((q) => q.id !== easy && (!q.needs || have.includes(q.needs)));
  const list: QuestEntry[] = [{ id: easy, progress: 0, claimed: false }];
  for (let i = 0; i < 2 && pool.length; i++) {
    const pick = pool.splice(rng.int(pool.length), 1)[0];
    list.push({ id: pick.id, progress: 0, claimed: false });
  }
  return { day, list, fields: [] };
}

/** The saved quests if they are today's, else a fresh draw. */
export function questsFor(saved: QuestState | undefined, day: number, seed: number, have: readonly QuestNeed[]): QuestState {
  return saved && saved.day === day ? saved : drawQuests(day, seed, have);
}

/** Count `amount` toward today's unclaimed quests that track `stat`; `key` names a field for `fields`. */
export function countQuest(q: QuestState, stat: QuestStat, amount: number, key?: string): QuestState {
  let fields = q.fields;
  if (stat === 'fields') {
    if (!key || fields.includes(key)) return q;
    fields = [...fields, key];
  }
  if (amount <= 0) return { ...q, fields };
  return {
    ...q,
    fields,
    list: q.list.map((e) => {
      const d = BY_ID.get(e.id);
      return d && d.stat === stat && !e.claimed ? { ...e, progress: Math.min(d.goal, e.progress + amount) } : e;
    }),
  };
}

export type ClaimResult = { ok: true; quests: QuestState; coins: number } | { ok: false; why: string };

/** Claim a finished quest's coins (once). */
export function claimQuest(q: QuestState, id: string, day: number): ClaimResult {
  const d = BY_ID.get(id);
  const e = q.list.find((x) => x.id === id);
  if (!d || !e || q.day !== day) return { ok: false, why: "That quest isn't one of today's." };
  if (e.claimed) return { ok: false, why: 'Already claimed.' };
  if (e.progress < d.goal) return { ok: false, why: 'Not finished yet.' };
  return { ok: true, coins: d.reward, quests: { ...q, list: q.list.map((x) => (x.id === id ? { ...x, claimed: true } : x)) } };
}

/** How many of today's quests are finished and waiting to be claimed (the badge). */
export function questsReady(q: QuestState): number {
  return q.list.filter((e) => !e.claimed && e.progress >= (BY_ID.get(e.id)?.goal ?? Infinity)).length;
}

// ---- Playtime gifts -------------------------------------------------------------------------------
// Six gifts across the first hour of a session, each opening once its time has passed since the
// game started. The last is a free Marble Bag.

export type GiftReward = number | 'bag';
export const GIFTS: readonly { minutes: number; reward: GiftReward }[] = [
  { minutes: 5, reward: 25 },
  { minutes: 10, reward: 40 },
  { minutes: 15, reward: 60 },
  { minutes: 25, reward: 90 },
  { minutes: 40, reward: 150 },
  { minutes: 60, reward: 'bag' },
];

export interface GiftStatus {
  index: number;
  minutes: number;
  reward: GiftReward;
  /** Seconds until it opens (0 = ready or claimed). */
  left: number;
  claimed: boolean;
}

/** Every gift's state, `played` = seconds of play this session, `opened` = indices claimed. */
export function giftStatus(played: number, opened: readonly number[]): GiftStatus[] {
  return GIFTS.map((g, index) => ({ index, minutes: g.minutes, reward: g.reward, left: Math.max(0, Math.ceil(g.minutes * 60 - played)), claimed: opened.includes(index) }));
}

/** The next gift to show on the button: the first unclaimed one (ready or counting down). */
export function nextGift(played: number, opened: readonly number[]): GiftStatus | null {
  return giftStatus(played, opened).find((g) => !g.claimed) ?? null;
}

export function claimGift(played: number, opened: readonly number[], index: number): { ok: true; reward: GiftReward; opened: number[] } | { ok: false; why: string } {
  const g = GIFTS[index];
  if (!g) return { ok: false, why: 'Which gift?' };
  if (opened.includes(index)) return { ok: false, why: 'Already opened.' };
  if (played < g.minutes * 60) return { ok: false, why: 'Not yet!' };
  return { ok: true, reward: g.reward, opened: [...opened, index] };
}

// ---- Tower floor pay ------------------------------------------------------------------------------

/** Coins for clearing each Tower floor the first time with a fighter (floor 8 is the Black Taw). */
export const TOWER_FLOOR_COINS = [60, 80, 100, 130, 160, 200, 260, 500] as const;

/**
 * Coins for beating floor `stage` (0-based) with a fighter whose best so far is `best` floors
 * cleared: paid only for a floor not cleared before with that fighter.
 */
export function towerFloorPay(stage: number, best: number): number {
  return stage >= best ? (TOWER_FLOOR_COINS[stage] ?? 0) : 0;
}

// ---- Titles ---------------------------------------------------------------------------------------

export const TITLES: readonly [number, string][] = [
  [1, 'Rookie'],
  [5, 'Flicker'],
  [10, 'Sharpshooter'],
  [20, 'Marble Master'],
  [35, 'Ring Legend'],
  [50, 'Ringer King'],
];

export function titleFor(level: number): string {
  let t = TITLES[0][1];
  for (const [at, name] of TITLES) if (level >= at) t = name;
  return t;
}

/** The title a level up to `level` newly earns, if any. */
export function newTitle(from: number, to: number): string | null {
  const hit = TITLES.filter(([at]) => at > from && at <= to);
  return hit.length ? hit[hit.length - 1][1] : null;
}
