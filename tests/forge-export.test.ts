/**
 * Golden file for the Rust port of Marble Forge (rust/crates/ringer-core/src/forge): marbles,
 * collectibles, bodies, flaws and looks over many seeds, uids and every tier. The Rust
 * generator must give exactly the same objects. Writes only when GOLDEN=1:
 *   GOLDEN=1 npx vitest run tests/forge-export.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  BOOK,
  bookProgress,
  collectibleFromId,
  describeBody,
  describeFlaws,
  generateMarble,
  hsl,
  isCollectibleId,
  localUid,
  marbleBody,
  marbleFixtures,
  marbleLook,
  mintCollectible,
  nextTier,
  phenomenonOdds,
  RARITY,
  Rng,
  surfaceFlaws,
  tierFor,
  TIERS,
  WEARS,
  wearFor,
  type Collectible,
  type Tier,
} from '../packages/marble-forge/src';
import { lookFor, MARBLES, MIB_LOOKS, uiColor } from '../src/game/marbles';

const OUT = 'rust/crates/ringer-core/tests/golden';

describe.runIf(process.env.GOLDEN === '1')('forge golden export', () => {
  it('writes forge.json', () => {
    const rng = new Rng(20261217);
    const word = () => Math.floor(rng.next() * 4294967296);

    // Marbles: rolled tiers over spread-out seeds, then every forced tier.
    const seeds = [0, 1, 2, 7, 424242, 2147483647, 2147483648, 4294967295];
    for (let i = 0; i < 300; i++) seeds.push(word());
    const generated: { seed: number; tier: Tier | null; marble: unknown }[] = [];
    for (const seed of seeds) generated.push({ seed, tier: null, marble: generateMarble(seed) });
    for (const tier of TIERS) for (let i = 0; i < 60; i++) generated.push({ seed: seeds[i * 5], tier, marble: generateMarble(seeds[i * 5], tier) });
    const looks = generated.slice(0, 40).map((g) => marbleLook(g.marble as ReturnType<typeof generateMarble>));

    // Collectibles: local, Steam and legacy uids, rolled and forced tiers.
    const uids: string[] = [];
    for (let i = 0; i < 200; i++) uids.push(localUid(word(), word()));
    for (let i = 0; i < 60; i++) uids.push(`s${word()}${word()}`);
    uids.push('g0', 'g1', 'g123', 'g007', 'g4294967295', 'g4294967296', 'g99999999999', 'g12345678901234567890123', `g${'9'.repeat(400)}`, 'Lfx1', 'x');
    const collectibles: { uid: string; tier: Tier | null; c: Collectible }[] = [];
    for (const uid of uids) collectibles.push({ uid, tier: null, c: mintCollectible(uid) });
    for (const tier of TIERS) for (let i = 0; i < 30; i++) collectibles.push({ uid: uids[i * 7], tier, c: mintCollectible(uids[i * 7], tier) });
    expect(collectibles.some((x) => x.c.shiny)).toBe(true);
    expect(collectibles.some((x) => x.c.effect !== 'none')).toBe(true);

    const ids = [
      ...collectibles.slice(0, 30).map((x) => x.c.id),
      'cR-s1', 'cM-abc', 'cC-L0123456789abcdef', `cE-${'a'.repeat(40)}`, `cE-${'a'.repeat(41)}`, 'cX-1', 'c-R', 'cR-', 'cR-ab_c', 'cr-abc',
      'g12', 'g', 'g12a', 'G12', 'ember', 'mib', 'tide', 'nope', '', 'cR-é',
    ];
    const fromId = ids.map((id) => ({ id, isId: isCollectibleId(id), c: collectibleFromId(id), look: lookFor(id) }));

    const bodyIds = [...ids, ...uids.slice(0, 150)];
    const bodies = bodyIds.map((id) => {
      const b = marbleBody(id);
      return { id, body: b, desc: describeBody(b) };
    });
    const flaws = bodyIds.map((id) => {
      const f = surfaceFlaws(id);
      return { id, flaws: f, desc: describeFlaws(f), descOpaque: describeFlaws(f, true) };
    });

    const rolls = [0, 1, 54.99, 55, 82.999, 83, 94.5, 95, 99.49, 99.5, 99.99, 100, 150, -1];
    const floats = [0, 0.01, 0.0699, 0.07, 0.15, 0.3799, 0.38, 0.45, 0.9, 0.999, 1, 2];
    const hsls: [number, number, number][] = [[0, 1, 0.5], [0.999999, 1, 0.5], [1.25, 0.4, 0.3], [-0.3, 0.7, 0.9], [0.5, 0, 1], [0.1666, 1, 0]];
    for (let i = 0; i < 40; i++) hsls.push([rng.range(-2, 2), rng.next(), rng.next()]);

    const golden = {
      phenomenonOdds: phenomenonOdds(),
      tierFor: rolls.map((t) => ({ t, tier: tierFor(t) })),
      hsl: hsls.map(([h, s, l]) => ({ h, s, l, hex: hsl(h, s, l) })),
      nextTier: TIERS.map((t) => ({ tier: t, next: nextTier(t) })),
      wearFor: floats.map((float) => ({ float, wear: wearFor(float) })),
      localUid: [[0, 0], [1, 4294967295], [0xdeadbeef, 0x10]].map(([a, b]) => ({ a, b, uid: localUid(a, b) })),
      rarity: RARITY,
      wears: WEARS,
      book: BOOK.map(({ id, name, needs, reward }) => ({ id, name, needs, reward })),
      bookProgress: bookProgress(collectibles.map((x) => x.c)),
      bookProgressSome: bookProgress(collectibles.slice(0, 12).map((x) => x.c)),
      marbles: Object.values(MARBLES),
      mibLooks: MIB_LOOKS,
      uiColor: [uiColor(MARBLES.ember), uiColor(MIB_LOOKS[0]), uiColor(undefined)],
      fixtures: marbleFixtures(),
      generated,
      looks,
      collectibles,
      fromId,
      bodies,
      flaws,
    };
    mkdirSync(OUT, { recursive: true });
    writeFileSync(`${OUT}/forge.json`, JSON.stringify(golden));
  });
});
