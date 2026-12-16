import { describe, expect, it } from 'vitest';
import { claimGift, claimQuest, countQuest, drawQuests, giftStatus, newTitle, nextGift, questDef, questsFor, questsReady, titleFor, towerFloorPay, TOWER_FLOOR_COINS, type QuestState } from '../src/core/progression';

describe('daily quests', () => {
  it('draws three different quests, the first an easy one, the same for the same day and player', () => {
    for (let day = 20000; day < 20060; day++) {
      const q = drawQuests(day, 4242, ['race', 'lobby']);
      expect(q.list).toHaveLength(3);
      expect(['play3', 'win1']).toContain(q.list[0].id);
      expect(new Set(q.list.map((e) => e.id)).size).toBe(3);
      expect(drawQuests(day, 4242, ['race', 'lobby'])).toEqual(q);
    }
  });

  it('never draws a quest for a part of the game this build lacks', () => {
    for (let day = 20000; day < 20200; day++) {
      const ids = drawQuests(day, day * 13, []).list.map((e) => e.id);
      expect(ids.some((id) => questDef(id)?.needs)).toBe(false);
    }
  });

  it('draws different days differently', () => {
    const days = new Set<string>();
    for (let day = 20000; day < 20030; day++) days.add(drawQuests(day, 7, ['race']).list.map((e) => e.id).join());
    expect(days.size).toBeGreaterThan(5);
  });

  it('keeps today\'s quests and draws fresh ones tomorrow', () => {
    const q = countQuest(drawQuests(100, 1, []), 'played', 1);
    expect(questsFor(q, 100, 1, [])).toBe(q);
    expect(questsFor(q, 101, 1, []).day).toBe(101);
  });

  it('counts progress, caps it at the goal, and pays once when finished', () => {
    let q: QuestState = { day: 5, list: [{ id: 'play3', progress: 0, claimed: false }, { id: 'cap10', progress: 0, claimed: false }, { id: 'fields2', progress: 0, claimed: false }], fields: [] };
    expect(claimQuest(q, 'play3', 5)).toEqual({ ok: false, why: 'Not finished yet.' });
    for (let i = 0; i < 5; i++) q = countQuest(q, 'played', 1);
    q = countQuest(q, 'captured', 7);
    expect(q.list.map((e) => e.progress)).toEqual([3, 7, 0]);
    expect(questsReady(q)).toBe(1);
    const c = claimQuest(q, 'play3', 5);
    expect(c).toMatchObject({ ok: true, coins: 60 });
    if (!c.ok) return;
    expect(questsReady(c.quests)).toBe(0);
    expect(claimQuest(c.quests, 'play3', 5)).toEqual({ ok: false, why: 'Already claimed.' });
    expect(claimQuest(c.quests, 'cap10', 6)).toEqual({ ok: false, why: "That quest isn't one of today's." });
  });

  it('counts each field once', () => {
    let q = { day: 1, list: [{ id: 'fields2', progress: 0, claimed: false }], fields: [] as string[] };
    q = countQuest(q, 'fields', 1, 'desk');
    q = countQuest(q, 'fields', 1, 'desk');
    expect(q.list[0].progress).toBe(1);
    q = countQuest(q, 'fields', 1, 'ice');
    expect(q.list[0].progress).toBe(2);
  });
});

describe('playtime gifts', () => {
  it('opens each gift once its time has passed, once', () => {
    expect(claimGift(4 * 60, [], 0)).toEqual({ ok: false, why: 'Not yet!' });
    const a = claimGift(5 * 60, [], 0);
    expect(a).toEqual({ ok: true, reward: 25, opened: [0] });
    expect(claimGift(5 * 60, [0], 0)).toEqual({ ok: false, why: 'Already opened.' });
    expect(claimGift(3600, [], 5)).toMatchObject({ ok: true, reward: 'bag' });
    expect(claimGift(3600, [], 9)).toMatchObject({ ok: false });
  });

  it('counts down to the next unclaimed gift', () => {
    expect(nextGift(0, [])).toMatchObject({ index: 0, left: 300 });
    expect(nextGift(400, [0])).toMatchObject({ index: 1, left: 200 });
    expect(nextGift(9999, [0, 1, 2, 3, 4, 5])).toBeNull();
    expect(giftStatus(700, [0]).map((g) => g.left)).toEqual([0, 0, 200, 800, 1700, 2900]);
  });
});

describe('Tower floor pay and titles', () => {
  it('pays a floor only the first time a fighter clears it', () => {
    expect(towerFloorPay(0, 0)).toBe(60);
    expect(towerFloorPay(3, 3)).toBe(130);
    expect(towerFloorPay(2, 5)).toBe(0);
    expect(towerFloorPay(7, 7)).toBe(500);
    expect(TOWER_FLOOR_COINS.reduce((a: number, b) => a + b, 0)).toBe(1490);
  });

  it('names a title for every level and reports the ones a level-up earns', () => {
    expect(titleFor(1)).toBe('Rookie');
    expect(titleFor(9)).toBe('Flicker');
    expect(titleFor(10)).toBe('Sharpshooter');
    expect(titleFor(99)).toBe('Ringer King');
    expect(newTitle(4, 5)).toBe('Flicker');
    expect(newTitle(5, 6)).toBeNull();
    expect(newTitle(8, 21)).toBe('Marble Master');
  });
});
