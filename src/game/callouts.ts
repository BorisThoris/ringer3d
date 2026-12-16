import { createStore } from './store';

/**
 * Words that pop over the table during a shot (the Roblox version's Juice.pow / capture / word /
 * stamp): "POW!" at hard hits, "+1" and combo calls as marbles leave the ring, "STICK!" when the
 * shooter stays in, a "LAST MARBLE!" stamp. Screen positions come from the view's projection;
 * the HUD draws and expires them.
 */

export type CalloutKind = 'pow' | 'plus' | 'combo' | 'word' | 'stamp' | 'flash';

export interface Callout {
  id: number;
  kind: CalloutKind;
  text: string;
  /** Screen position in CSS pixels (absent = centre of the screen). */
  x?: number;
  y?: number;
  color?: string;
  born: number;
}

const LIFE: Record<CalloutKind, number> = { pow: 700, plus: 1100, combo: 1400, word: 1300, stamp: 1500, flash: 260 };

export const callouts = createStore<{ list: Callout[] }>({ list: [] });
let next = 0;

export function callout(kind: CalloutKind, text: string, at?: { x: number; y: number } | null, color?: string) {
  const now = performance.now();
  const c: Callout = { id: ++next, kind, text, x: at?.x, y: at?.y, color, born: now };
  callouts.set((s) => ({ list: [...s.list.filter((o) => now - o.born < LIFE[o.kind]), c].slice(-12) }));
  setTimeout(() => callouts.set((s) => ({ list: s.list.filter((o) => o.id !== c.id) })), LIFE[kind]);
}

export function clearCallouts() {
  callouts.set({ list: [] });
}

/** The combo call for the nth marble out of the ring in one shot (none for the first). */
export function comboWord(n: number): string | null {
  return n < 2 ? null : (['DOUBLE!', 'TRIPLE!', 'MEGA!', 'ULTRA!'][n - 2] ?? 'UNSTOPPABLE!');
}

// QA hook (like engine's __ringer): lets the screenshot runs show any callout on demand.
(globalThis as unknown as { __ringerCallout: typeof callout }).__ringerCallout = callout;
