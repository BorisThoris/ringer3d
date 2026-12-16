import type { MarbleLook } from '../../packages/marble-forge/src/look';
import type { Wallet } from './economy';

/**
 * Named marbles beyond the starting nine, ported from the Roblox version (Config.MARBLES / ART /
 * MarbleFX):
 * - the Premium Collection, each one alive inside, bought once for coins (no paid-random path);
 * - Golden Taw, Prism, Aurora and Comet, earned (Roblox sold the first two and rationed the rest);
 * - Ruby Heart, Moss Agate and Sunset, free picks like the other named marbles.
 * Their "alive inside" effects reuse marble-forge's phenomena, tinted per marble.
 */

export type NamedRarity = 'Common' | 'Rare' | 'Epic' | 'Legendary' | 'Mythic';

export interface NamedMarble {
  look: MarbleLook;
  rarity: NamedRarity;
  /** Coins, for the Premium Collection. */
  price?: number;
  /** How an earned one is earned (shown on its locked card). */
  earn?: string;
  tagline: string;
}

const look = (
  id: string,
  name: string,
  core: MarbleLook['core'],
  base: string,
  accent: string,
  accent2: string,
  clarity: number,
  glow: number,
  ui: string,
  extra: Partial<MarbleLook> = {},
): MarbleLook => ({ id, name, core, base, accent, accent2, clarity, glow, ui, ...extra });

export const PREMIUM: NamedMarble[] = [
  { rarity: 'Rare', price: 900, tagline: 'Sugar-pink swirls and rainbow sprinkles', look: look('candy', 'Candy Swirl', 'swirl', '#ffd2eb', '#ff50aa', '#ffffff', 0.7, 0.4, '#ff50aa', { finish: 'glitter', sparkle: 0.9 }) },
  { rarity: 'Epic', price: 2200, tagline: "Shake it: it's snowing inside", look: look('globe', 'Snow Globe', 'clearie', '#ebf8ff', '#78c8ff', '#ffffff', 0.95, 0.3, '#78c8ff', { effect: 'starfall', effectColor: '#ffffff' }) },
  { rarity: 'Epic', price: 2600, tagline: 'Glowing blobs rise through it, forever', look: look('lavalamp', 'Lava Lamp', 'clearie', '#5a1438', '#ff781e', '#ffd23f', 0.8, 1, '#ff781e', { effect: 'inferno', effectColor: '#ff781e' }) },
  { rarity: 'Epic', price: 3200, tagline: 'A lightning storm trapped in glass', look: look('thunder', 'Thunderball', 'clearie', '#1e1a46', '#5ac8ff', '#c87aff', 0.75, 1, '#5ac8ff', { effect: 'storm', effectColor: '#5ac8ff' }) },
  { rarity: 'Legendary', price: 4800, tagline: 'Ghost wisps that fade in and out', look: look('phantom', 'Phantom', 'clearie', '#e1f0ff', '#a0dcff', '#ffffff', 0.95, 0.6, '#a0dcff', { effect: 'aurora', effectColor: '#cfeaff' }) },
  { rarity: 'Legendary', price: 6500, tagline: 'A live flame burns in its eye', look: look('dragon', "Dragon's Eye", 'catseye', '#3c0800', '#ff6e00', '#ffd23f', 0.5, 1, '#ff6e00', { effect: 'inferno', effectColor: '#ff6e00' }) },
  { rarity: 'Legendary', price: 7500, tagline: 'Rainbow glitter, stardust and three little moons', look: look('unicorn', 'Unicorn Dream', 'opal', '#fff0ff', '#c878ff', '#7af0ff', 0.8, 0.9, '#c878ff', { finish: 'holo', sparkle: 0.8, effect: 'starfall', effectColor: '#e8a6ff' }) },
  { rarity: 'Mythic', price: 15000, tagline: 'It swallows the light. Moons included.', look: look('blackhole', 'Black Hole', 'galaxy', '#0a0618', '#aa5aff', '#ffd36b', 0.5, 1, '#aa5aff', { effect: 'void', effectColor: '#aa5aff' }) },
];

export const EARNED: NamedMarble[] = [
  { rarity: 'Legendary', earn: 'Win a match 13 to 0', tagline: 'Solid gold, for a clean sweep', look: look('gold', 'Golden Taw', 'steelie', '#ffc83c', '#fff0a0', '#ffffff', 0, 0.4, '#ffc83c', { finish: 'metallic' }) },
  { rarity: 'Legendary', earn: 'Reach level 20', tagline: 'Every colour at once', look: look('prism', 'Prism', 'opal', '#f0f0ff', '#ff5adc', '#7af0ff', 0.75, 0.9, '#ff5adc', { finish: 'prism' }) },
  { rarity: 'Epic', earn: 'Own a marble with a phenomenon inside', tagline: 'Northern lights in green glass', look: look('aurora', 'Aurora', 'neon', '#14283c', '#50ffaa', '#7a6bff', 0.55, 1, '#50ffaa', { effect: 'aurora', effectColor: '#50ffaa' }) },
  { rarity: 'Epic', earn: 'Open 25 Marble Bags', tagline: 'A tail of blue fire', look: look('comet', 'Comet', 'clearie', '#fafaff', '#5aa0ff', '#ffffff', 0.9, 0.9, '#5aa0ff', { effect: 'starfall', effectColor: '#5aa0ff' }) },
];

export const FREE_NAMED: NamedMarble[] = [
  { rarity: 'Legendary', tagline: 'Deep red, warm at the core', look: look('ruby', 'Ruby Heart', 'swirl', '#96001e', '#ff3c5a', '#ffd0d8', 0.45, 0.7, '#ff3c5a') },
  { rarity: 'Rare', tagline: 'Green layers like river stone', look: look('moss', 'Moss Agate', 'onionskin', '#506e46', '#c8e696', '#f0f5dc', 0.5, 0.1, '#8cc864') },
  { rarity: 'Epic', tagline: 'The last hour of a summer day', look: look('sunset', 'Sunset', 'onionskin', '#ff9646', '#ff3c78', '#ffe08a', 0.6, 0.6, '#ff7a50') },
];

export const NAMED_EXTRA: Record<string, NamedMarble> = Object.fromEntries([...PREMIUM, ...EARNED, ...FREE_NAMED].map((m) => [m.look.id, m]));

/** Premium and earned marbles held, by id (free named ones are always held). */
export function holds(w: Wallet, id: string): boolean {
  if (FREE_NAMED.some((m) => m.look.id === id)) return true;
  return (w.named ?? []).includes(id);
}

export type BuyNamed = { ok: true; wallet: Wallet } | { ok: false; why: string };

/** Buy one of the Premium Collection, once. */
export function buyNamed(w: Wallet, id: string): BuyNamed {
  const m = PREMIUM.find((p) => p.look.id === id);
  if (!m || m.price === undefined) return { ok: false, why: 'Not for sale.' };
  if (holds(w, id)) return { ok: false, why: 'You already have it.' };
  if (w.coins < m.price) return { ok: false, why: `Not enough coins: ${m.price - w.coins} more.` };
  return { ok: true, wallet: { ...w, coins: w.coins - m.price, named: [...(w.named ?? []), id] } };
}

/** Grant an earned marble; null when it's not earnable or already held. */
export function grantNamed(w: Wallet, id: string): Wallet | null {
  if (!EARNED.some((e) => e.look.id === id) || holds(w, id)) return null;
  return { ...w, named: [...(w.named ?? []), id] };
}

/** Which earned marbles a player's numbers have just reached (the sweep is granted where it happens). */
export function earnedNow(w: Wallet, level: number, hasPhenomenon: boolean): string[] {
  const due: string[] = [];
  if (level >= 20) due.push('prism');
  if (hasPhenomenon) due.push('aurora');
  if (w.bagsOpened >= 25) due.push('comet');
  return due.filter((id) => !holds(w, id));
}
