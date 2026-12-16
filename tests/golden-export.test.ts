/**
 * Golden files for the Rust port (rust/crates/ringer-core): real matches on every field and
 * difficulty, with seeded shots, recording the layout and hash after each one. The Rust sim
 * replays them and must agree. Writes only when GOLDEN=1, so the normal suite skips it:
 *   GOLDEN=1 npx vitest run tests/golden-export.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { Match } from '../src/core/match';
import { initPhysics } from '../src/core/physics';
import { Rng } from '../src/core/rng';
import type { Shot } from '../src/core/types';
import { ARENAS, type ArenaId } from '../src/game/arenas';
import { DIFFICULTIES, generateMap } from '../src/game/maps';

const OUT = 'rust/crates/ringer-core/tests/golden';
const SHOTS = 14;

describe.runIf(process.env.GOLDEN === '1')('golden export', () => {
  it('writes one file per field', async () => {
    await initPhysics();
    mkdirSync(OUT, { recursive: true });
    for (const arena of Object.keys(ARENAS) as ArenaId[]) {
      const games = [];
      for (const difficulty of DIFFICULTIES) {
        const map = generateMap({ arena, difficulty, seed: 7 });
        const seed = 1000 + games.length;
        const m = new Match({
          players: [
            { id: 'a', name: 'A', marble: 'ember', kind: 'human' },
            { id: 'b', name: 'B', marble: 'tide', kind: 'human' },
          ],
          seed,
          surface: ARENAS[arena].surface,
          pieces: map.pieces,
        });
        const start = m.current;
        const rng = new Rng(seed * 31 + 5);
        const shots: { shot: Shot; first: boolean; player: number; steps: number; impacts: number; impactSum: number; layout: unknown; hash: string; scores: number[] }[] = [];
        for (let i = 0; i < SHOTS && m.phase === 'aim'; i++) {
          // Aim roughly at the cross from where the shooter will be, with a spread.
          const place = m.seatAngle(m.current) + rng.range(-0.6, 0.6);
          const from = m.shooterRestPosition() ?? { x: Math.cos(place) * 5.75, z: Math.sin(place) * 5.75 };
          const aim = Math.atan2(-from.z, -from.x) + rng.range(-0.25, 0.25);
          const shot: Shot = { placeAngle: place, aimAngle: aim, power: rng.range(0.35, 1), spin: rng.range(-1, 1) };
          const first = m.firstShotOfTurn;
          const player = m.current;
          let impacts = 0;
          let impactSum = 0;
          const off = m.on((e) => {
            if (e.type === 'impact') {
              impacts++;
              impactSum += e.strength;
            }
          });
          expect(m.shoot(shot)).toBe(true);
          const steps0 = 0;
          let steps = steps0;
          while (m.phase === 'rolling') {
            m.step();
            steps++;
          }
          off();
          shots.push({ shot: m.lastShot!, first, player, steps, impacts, impactSum, layout: m.layout, hash: m.hash(), scores: [...m.scores] });
        }
        games.push({ arena, difficulty, seed, surface: ARENAS[arena].surface, pieces: map.pieces, start, shots });
      }
      writeFileSync(`${OUT}/${arena}.json`, JSON.stringify({ arena, games }, null, 1));
    }
  }, 600_000);
});
