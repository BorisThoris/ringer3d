import { describe, expect, it } from 'vitest';
import { comboWord } from '../src/game/callouts';

describe('combo calls', () => {
  it('names the 2nd to 5th marble of a shot, then stays UNSTOPPABLE', () => {
    expect(comboWord(1)).toBeNull();
    expect([2, 3, 4, 5].map(comboWord)).toEqual(['DOUBLE!', 'TRIPLE!', 'MEGA!', 'ULTRA!']);
    expect(comboWord(6)).toBe('UNSTOPPABLE!');
    expect(comboWord(13)).toBe('UNSTOPPABLE!');
  });
});
