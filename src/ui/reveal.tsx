import { useEffect, useState, type CSSProperties } from 'react';
import { createPortal } from 'react-dom';
import { collectibleFromId } from '../core/collectible';
import type { Tier } from '../core/marbleGen';
import { lookFor } from '../game/marbles';
import { revealSting, shakeTick, uiSound, type RevealTier } from '../render/uiSounds';
import { tap } from './components';
import { Marble3D } from './components';
import { Confetti } from './Hud';
import './reveal.css';

/**
 * Opening a Marble Bag, the way the Roblox version stages it (Client reveal() + Kit.showcase):
 * the bag shakes on rising ticks, bursts in a flash of the rarity's colour, and the marble pops
 * in over a glow, turning light rays and twinkles; then its rarity, wear and float. Epic and up
 * throw confetti. Tap to skip; it calls `onDone` when it's over.
 */

const TIER_COLOUR: Record<Tier, string> = { Common: '#cfd6e4', Rare: '#3d9bff', Epic: '#b05cff', Legendary: '#ffb81f', Mythic: '#ff3d7f' };
const STING: Record<Tier, RevealTier> = { Common: 'common', Rare: 'rare', Epic: 'epic', Legendary: 'legendary', Mythic: 'legendary' };

const SHAKES = 9;
const BEAT = 150;

export function BagReveal({ id, onDone }: { id: string; onDone: () => void }) {
  const c = collectibleFromId(id);
  const look = lookFor(id);
  const tier: Tier = c?.tier ?? 'Common';
  const colour = TIER_COLOUR[tier];
  const big = tier === 'Legendary' || tier === 'Mythic';
  const [phase, setPhase] = useState<'shake' | 'burst' | 'show'>('shake');
  const [beat, setBeat] = useState(0);

  useEffect(() => {
    if (phase !== 'shake') return;
    if (beat >= SHAKES) {
      setPhase('burst');
      return;
    }
    shakeTick(beat, SHAKES);
    const t = setTimeout(() => setBeat((b) => b + 1), BEAT - beat * 6);
    return () => clearTimeout(t);
  }, [phase, beat]);

  useEffect(() => {
    if (phase !== 'burst') return;
    uiSound('pop');
    revealSting(STING[tier]);
    const t = setTimeout(() => setPhase('show'), 260);
    return () => clearTimeout(t);
  }, [phase, tier]);

  const skip = () => {
    tap();
    if (phase === 'show') onDone();
    else {
      revealSting(STING[tier]);
      setPhase('show');
    }
  };

  // On the body: the shop panel is blurred, which would trap a fixed overlay inside it.
  return createPortal(
    <div className={`bag-reveal ${phase} tier-${tier.toLowerCase()}`} style={{ '--rc': colour } as CSSProperties} onClick={skip} role="dialog" aria-label="Opening a Marble Bag">
      {phase !== 'shake' && <div className="reveal-flash" aria-hidden />}
      {phase === 'shake' && (
        <div className="reveal-bag" style={{ '--shake': `${4 + beat * 1.6}deg` } as CSSProperties} aria-hidden>
          <div className="bag" />
        </div>
      )}
      {phase === 'show' && (
        <div className="reveal-stage">
          <div className="reveal-rays" aria-hidden />
          <div className="reveal-glow" aria-hidden />
          <div className="reveal-twinkles" aria-hidden>
            {Array.from({ length: big ? 14 : 8 }, (_, i) => (
              <i key={i} style={{ '--a': `${(i / (big ? 14 : 8)) * 360 + i * 7}deg`, '--d': `${(i % 5) * 180}ms` } as CSSProperties} />
            ))}
          </div>
          <div className="reveal-marble">
            <Marble3D id={id} size={220} live />
          </div>
          {(tier === 'Epic' || big) && <Confetti count={big ? 60 : 30} />}
          <div className="reveal-text">
            <small style={{ color: colour }}>
              {c?.shiny ? '✦ Shiny ' : ''}
              {tier}
            </small>
            <h2>{look.name}</h2>
            {c && (
              <p>
                {c.wear} · float {c.float.toFixed(4)}
                {c.effect && c.effect !== 'none' ? ` · ${c.effect} inside` : ''}
              </p>
            )}
            <span className="reveal-hint">Tap to continue</span>
          </div>
        </div>
      )}
    </div>,
    document.body,
  );
}
