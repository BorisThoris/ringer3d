import { createStore } from './store';

/**
 * First-game coaching (the Roblox version's Coach.luau): a friendly card the first time a player
 * reaches a moment worth explaining, each shown once per device.
 */

export const COACH_TIPS = {
  welcome: { icon: '👋', text: 'Welcome to Ringer! Try a Quick match, or climb the Tower.' },
  goal: { icon: '💥', text: 'Knock marbles OUT of the ring to win them!' },
  capture: { icon: '🏆', text: 'Yes! You won a marble. Most marbles wins the game.' },
  stick: { icon: '🎯', text: 'Your shooter stayed in the ring: you shoot again from where it stopped.' },
  quests: { icon: '📜', text: 'Every day brings three new quests. Finish them for coins.' },
} as const;
export type CoachTip = keyof typeof COACH_TIPS;

const KEY = 'ringer3d.coach.v1';

function seen(): string[] {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? '[]');
  } catch {
    return [];
  }
}

export const coachStore = createStore<{ tip: CoachTip | null }>({ tip: null });

/** Show a tip if this device has never seen it. */
export function coach(tip: CoachTip) {
  const s = seen();
  if (s.includes(tip) || coachStore.get().tip === tip) return;
  try {
    localStorage.setItem(KEY, JSON.stringify([...s, tip]));
  } catch {
    /* storage unavailable: the tip still shows once this session */
  }
  coachStore.set({ tip });
}

export function coachDone() {
  coachStore.set({ tip: null });
}
