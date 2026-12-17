use crate::*;

fn assert_clean(name: &str, s: &[f32]) {
    assert!(!s.is_empty(), "{name}: empty");
    assert!(s.iter().all(|x| x.is_finite()), "{name}: NaN/inf");
    let p = peak(s);
    assert!(p <= 1.0, "{name}: peak {p} beyond ±1");
    assert!(p > 1e-3, "{name}: silent (peak {p})");
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn every_sound_is_non_empty_finite_and_within_full_scale() {
    for ev in Sfx::catalog() {
        assert_clean(&ev.name(), &render(&ev));
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn rendering_is_deterministic_to_the_byte() {
    for ev in Sfx::catalog() {
        let a = encode_wav_i16(&render(&ev), 1, SAMPLE_RATE);
        let b = encode_wav_i16(&render(&ev), 1, SAMPLE_RATE);
        assert_eq!(a, b, "{}", ev.name());
        let fa: Vec<u32> = render(&ev).iter().map(|x| x.to_bits()).collect();
        let fb: Vec<u32> = render(&ev).iter().map(|x| x.to_bits()).collect();
        assert_eq!(fa, fb, "{}", ev.name());
    }
    // The seed is the only source of variation (Math.random in TS).
    let ev = Sfx::Clack {
        strength: 500.0,
        kind: ContactKind::Marble,
    };
    assert_ne!(render_seeded(&ev, 1), render_seeded(&ev, 2));
    assert_eq!(render_seeded(&ev, 7), render_seeded(&ev, 7));
}

/// Durations are the TS recipes' last `stop()` times, worked out by hand from the TS source.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn durations_match_the_ts_stop_times() {
    let cases: &[(Sfx, f64)] = &[
        (
            Sfx::Clack {
                strength: 500.0,
                kind: ContactKind::Marble,
            },
            0.11,
        ),
        (
            Sfx::Clack {
                strength: 500.0,
                kind: ContactKind::Kerb,
            },
            0.16,
        ),
        (
            Sfx::Clack {
                strength: 500.0,
                kind: ContactKind::Bumper,
            },
            0.16,
        ),
        (Sfx::Chime(Chime::Capture), 0.74),
        (Sfx::Chime(Chime::Turn), 0.67),
        (Sfx::Chime(Chime::Win), 1.04),
        (Sfx::Chime(Chime::Lose), 0.74),
        (Sfx::Chime(Chime::Tap), 0.6),
        (Sfx::Ui(UiSound::Coin), 0.375),
        (Sfx::Ui(UiSound::Buy), 0.915),
        (Sfx::Ui(UiSound::Equip), 1.015),
        (Sfx::Ui(UiSound::Whoosh), 0.47),
        (Sfx::Ui(UiSound::Pop), 0.2),
        (Sfx::Ui(UiSound::Boing), 0.5),
        (Sfx::Ui(UiSound::CoinFly), 0.615),
        (Sfx::Ui(UiSound::LevelUp), 1.615),
        (Sfx::Ui(UiSound::Fanfare), 2.25),
        (Sfx::Ui(UiSound::Tick), 0.085),
        (Sfx::Reveal(RevealTier::Common), 0.875),
        (Sfx::Reveal(RevealTier::Rare), 0.935),
        (Sfx::Reveal(RevealTier::Epic), 1.715),
        (Sfx::Reveal(RevealTier::Legendary), 2.215),
        (Sfx::ShakeTick { i: 3, n: 8 }, 0.085),
        (
            Sfx::Launch {
                power: 0.5,
                surface: Surface::Wood,
            },
            0.12,
        ),
    ];
    for (ev, secs) in cases {
        assert!(
            (ev.duration() - secs).abs() < 1e-9,
            "{}: {} vs {}",
            ev.name(),
            ev.duration(),
            secs
        );
        let n = render(ev).len() as f64;
        assert!(
            (n - secs * SAMPLE_RATE as f64).abs() <= 1.0,
            "{}: {} samples for {} s",
            ev.name(),
            n,
            secs
        );
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn clacks_follow_the_impulse_law() {
    // vol = min(1, log10(1 + s) / 3.2); silent below 0.04.
    assert!(clack_volume(0.2) < CLACK_GATE);
    assert!(
        render(&Sfx::Clack {
            strength: 0.2,
            kind: ContactKind::Marble
        })
        .is_empty()
    );
    assert!((clack_volume(10f64.powf(3.2) - 1.0) - 1.0).abs() < 1e-9);
    assert_eq!(clack_volume(1e9), 1.0);
    let soft = peak(&render(&Sfx::Clack {
        strength: 30.0,
        kind: ContactKind::Kerb,
    }));
    let hard = peak(&render(&Sfx::Clack {
        strength: 1500.0,
        kind: ContactKind::Kerb,
    }));
    assert!(hard > soft * 1.5, "soft {soft} hard {hard}");
    assert_eq!(
        hit_juice(121.0, ContactKind::Bumper),
        Some(Sfx::Ui(UiSound::Boing))
    );
    assert_eq!(
        hit_juice(701.0, ContactKind::Marble),
        Some(Sfx::Ui(UiSound::Pop))
    );
    assert_eq!(hit_juice(500.0, ContactKind::Marble), None);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn rolling_follows_speed_and_stays_bounded() {
    for s in Surface::ALL {
        let mut r = RollingSynth::new(3);
        r.set_surface(s);
        let mut quiet = vec![0.0f32; 4800];
        r.fill(&mut quiet, 1.0);
        assert_eq!(peak(&quiet), 0.0, "{s:?} rolls at rest");
        r.set_speed(40.0);
        let mut loud = vec![0.0f32; 48_000];
        r.fill(&mut loud, 1.0);
        assert!(
            loud.iter().all(|x| x.is_finite()) && peak(&loud) <= 1.0,
            "{s:?}"
        );
        assert!(rms(&loud[24_000..]) > 1e-3, "{s:?} silent while rolling");
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn pad_fades_in_and_is_deterministic() {
    for m in Mood::ALL {
        let mut a = PadSynth::new(m, 11);
        let mut b = PadSynth::new(m, 11);
        let (mut x, mut y) = (vec![0.0f32; 4 * 48_000], vec![0.0f32; 4 * 48_000]);
        a.fill(&mut x, 1.0);
        b.fill(&mut y, 1.0);
        assert_eq!(x, y, "{m:?}");
        assert!(x.iter().all(|s| s.is_finite()) && peak(&x) <= 1.0);
        assert!(
            rms(&x[..4800]) < rms(&x[3 * 48_000..]),
            "{m:?} does not fade in"
        );
        assert!(rms(&x[3 * 48_000..]) > 1e-3, "{m:?} silent");
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn mixer_limits_voices_throttles_clacks_and_obeys_volumes() {
    let mut m = Mixer::new(Volumes::default(), 1);
    m.max_voices = 4;
    for _ in 0..10 {
        m.trigger(Sfx::Chime(Chime::Win), 1.0, 0.0);
    }
    assert_eq!(m.active_voices(), 4);

    // Two clacks within 12 ms: only the first sounds.
    let mut m = Mixer::new(Volumes::default(), 1);
    let clack = Sfx::Clack {
        strength: 400.0,
        kind: ContactKind::Marble,
    };
    assert!(m.trigger(clack, 1.0, 0.0).is_some());
    assert!(m.trigger(clack, 1.0, 0.0).is_none());
    let mut buf = vec![0.0f32; 2 * 600];
    m.fill_stereo(&mut buf); // 12.5 ms later
    assert!(m.trigger(clack, 1.0, 0.0).is_some());
    // A clack under the gate is silent but still arms the throttle (audio.ts order).
    m.fill_stereo(&mut buf);
    let soft = Sfx::Clack {
        strength: 0.1,
        kind: ContactKind::Marble,
    };
    assert!(m.trigger(soft, 1.0, 0.0).is_none());
    assert!(m.trigger(clack, 1.0, 0.0).is_none());

    // Volumes: music 0 silences the pad, sfx 0 silences UI too (TS routed UI via sfx).
    let mut m = Mixer::new(
        Volumes {
            music: 0.0,
            sfx: 0.0,
            ..Volumes::default()
        },
        1,
    );
    m.start_pad(Mood::Calm);
    m.set_rolling(50.0);
    m.trigger(Sfx::Ui(UiSound::Coin), 1.0, 0.0);
    let mut out = vec![0.0f32; 2 * 9600];
    m.fill_stereo(&mut out);
    assert_eq!(peak(&out), 0.0);

    // Everything at once stays within ±1.
    let mut m = Mixer::new(
        Volumes {
            master: 1.0,
            sfx: 1.0,
            music: 1.0,
            ui: 1.0,
        },
        1,
    );
    m.start_pad(Mood::Bright);
    m.set_rolling(100.0);
    for ev in Sfx::catalog() {
        m.trigger(ev, 1.0, 0.3);
    }
    let mut out = vec![0.0f32; 2 * 48_000];
    m.fill_stereo(&mut out);
    assert!(out.iter().all(|x| x.is_finite() && x.abs() <= 1.0));

    assert!((distance_gain(1.0, 1.0, 1.0) - 1.0).abs() < 1e-12);
    assert!((distance_gain(3.0, 1.0, 1.0) - 1.0 / 3.0).abs() < 1e-12);
    let (l, r) = pan_gains(0.0);
    assert!((l - r).abs() < 1e-6 && (l * l + r * r - 1.0).abs() < 1e-5);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn wav_header_is_valid() {
    let w = encode_wav_i16(&[0.0, 1.0, -1.0, 0.5], 1, SAMPLE_RATE);
    assert_eq!(&w[0..4], b"RIFF");
    assert_eq!(&w[8..16], b"WAVEfmt ");
    assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()), 36 + 8);
    assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 48_000);
    assert_eq!(&w[36..40], b"data");
    assert_eq!(i16::from_le_bytes([w[46], w[47]]), 32767);
    assert_eq!(i16::from_le_bytes([w[48], w[49]]), -32767);
}

/// The mixer renders with a different seed per voice, so the loud, seeded sounds must stay
/// within ±1 for any seed, not just the default one.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn loud_sounds_stay_within_full_scale_for_many_seeds() {
    let hot = [
        Sfx::Clack {
            strength: 1e6,
            kind: ContactKind::Marble,
        },
        Sfx::Clack {
            strength: 1e6,
            kind: ContactKind::Kerb,
        },
        Sfx::Reveal(RevealTier::Epic),
        Sfx::Reveal(RevealTier::Legendary),
        Sfx::Ui(UiSound::LevelUp),
        Sfx::Launch {
            power: 1.0,
            surface: Surface::Grass,
        },
        Sfx::Launch {
            power: 1.0,
            surface: Surface::Wood,
        },
    ];
    for ev in hot {
        let seeds: u32 = if matches!(ev, Sfx::Clack { .. } | Sfx::Launch { .. }) {
            400
        } else {
            40
        };
        let mut worst = 0.0f32;
        for seed in 0..seeds {
            let s = render_seeded(&ev, seed.wrapping_mul(0x9e37_79b9) ^ 0x1234);
            assert!(s.iter().all(|x| x.is_finite()), "{} seed {seed}", ev.name());
            worst = worst.max(peak(&s));
        }
        assert!(
            worst < 1.0,
            "{}: peak {worst} over {seeds} seeds",
            ev.name()
        );
        // Only the hard marble clack may lean on the limiter; everything else must stay
        // below its knee, i.e. be rendered exactly as the recipe says.
        if !matches!(
            ev,
            Sfx::Clack {
                kind: ContactKind::Marble,
                ..
            }
        ) {
            assert!(
                (worst as f64) < crate::dsp::LIMIT_KNEE,
                "{}: peak {worst} reaches the limiter",
                ev.name()
            );
        }
    }
}

/// NEW flick: louder with power, and its level follows `tapVol` across surfaces.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn launch_loudness_follows_power_and_tap_volume() {
    let lv = |power: f64, surface: Surface| rms(&render(&Sfx::Launch { power, surface })) as f64;
    assert!(lv(1.0, Surface::Concrete) > lv(0.1, Surface::Concrete) * 1.5);
    for s in Surface::ALL {
        let expect = crate::sfx::LAUNCH_RMS * s.tap_vol();
        let got = lv(1.0, s);
        assert!(
            (got / expect - 1.0).abs() < 0.01,
            "{s:?}: rms {got} vs {expect}"
        );
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn samples_are_chosen_as_audio_ts_chooses() {
    let marble = |strength: f64| Sfx::Clack {
        strength,
        kind: ContactKind::Marble,
    };
    // Glass take by volume: light <= 0.4 < medium <= 0.75 < heavy; gain 0.25 + vol*0.75; rate 1.15 +-6%.
    for (strength, set) in [
        (10.0, "impactGlass_light"),
        (100.0, "impactGlass_medium"),
        (1500.0, "impactGlass_heavy"),
    ] {
        let p = sample_for(&marble(strength), Surface::Wood, 9).unwrap();
        assert_eq!(p.set, set, "strength {strength}");
        assert!((p.gain - (0.25 + clack_volume(strength) * 0.75)).abs() < 1e-12);
        assert!(p.rate >= 1.15 * 0.94 && p.rate < 1.15 * 1.06);
    }
    // Too soft: neither recording nor synth.
    assert!(sample_for(&marble(0.2), Surface::Wood, 9).is_none());
    // Boundary: the ground's own material at vol * kerbVol, rate 1 +-6%.
    let kerb = Sfx::Clack {
        strength: 900.0,
        kind: ContactKind::Kerb,
    };
    let p = sample_for(&kerb, Surface::Gravel, 3).unwrap();
    assert_eq!(p.set, "impactMining");
    assert!((p.gain - clack_volume(900.0) * 0.8).abs() < 1e-12);
    assert!(p.rate >= 0.94 && p.rate < 1.06);
    // Bumper: a punch at 0.35 + vol*0.65, rate 1.1.
    let p = sample_for(
        &Sfx::Clack {
            strength: 900.0,
            kind: ContactKind::Bumper,
        },
        Surface::Turf,
        3,
    )
    .unwrap();
    assert_eq!(p.set, "impactPunch_medium");
    assert!((p.gain - (0.35 + clack_volume(900.0) * 0.65)).abs() < 1e-12);
    assert!(p.rate >= 1.1 * 0.94 && p.rate < 1.1 * 1.06);
    // Flick: the launch's own surface tap at tapVol * (0.4 + power*0.6).
    let p = sample_for(
        &Sfx::Launch {
            power: 0.5,
            surface: Surface::Ice,
        },
        Surface::Wood,
        3,
    )
    .unwrap();
    assert_eq!(p.set, "footstep_snow");
    assert!((p.gain - 0.3 * 0.7).abs() < 1e-12);
    // Synth-only events.
    assert!(sample_for(&Sfx::Chime(Chime::Win), Surface::Wood, 1).is_none());
    assert!(sample_for(&Sfx::Ui(UiSound::Pop), Surface::Wood, 1).is_none());
    // Seeded: same seed same pick; every take reachable; file name matches.
    assert_eq!(
        sample_for(&kerb, Surface::Wood, 77),
        sample_for(&kerb, Surface::Wood, 77)
    );
    let mut seen = [false; TAKES];
    for seed in 0..200 {
        let p = sample_for(&kerb, Surface::Wood, seed).unwrap();
        assert_eq!(p.file, take_file(p.set, p.take));
        seen[p.take] = true;
    }
    assert!(seen.iter().all(|&s| s), "takes {seen:?}");
    // Every set any surface or event can pick is in the shipped list.
    for s in Surface::ALL {
        let ss = s.sounds();
        assert!(SAMPLE_SETS.contains(&ss.kerb) && SAMPLE_SETS.contains(&ss.tap));
    }
    assert_eq!(all_sample_files().len(), 75);
}

/// The shipped files exist and are Ogg (native only: wasm has no file system).
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn shipped_sample_files_exist() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(SAMPLE_DIR);
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".ogg"))
        .collect();
    on_disk.sort();
    let mut wanted = all_sample_files();
    wanted.sort();
    assert_eq!(
        on_disk, wanted,
        "assets/sfx must hold exactly the used takes"
    );
    for f in &wanted {
        let b = std::fs::read(dir.join(f)).unwrap();
        assert_eq!(&b[..4], b"OggS", "{f}");
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn clack_gate_throttles_both_paths() {
    let mut g = ClackGate::default();
    assert!(g.allow(0.0, 500.0));
    assert!(!g.allow(0.005, 500.0));
    assert!(g.allow(0.013, 500.0));
    assert!(!g.allow(0.030, 0.1)); // too soft, but arms the throttle
    assert!(!g.allow(0.035, 500.0));
    assert!(g.allow(0.050, 500.0));
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn charge_hum_follows_power() {
    let mut c = ChargeSynth::new();
    let mut idle = vec![0.0f32; 4800];
    c.fill(&mut idle, 1.0);
    assert_eq!(peak(&idle), 0.0, "hums while not charging");
    let level = |power: f64| {
        let mut c = ChargeSynth::new();
        c.set_power(Some(power));
        let mut out = vec![0.0f32; 48_000];
        c.fill(&mut out, 1.0);
        assert!(out.iter().all(|x| x.is_finite()));
        (rms(&out[24_000..]), peak(&out))
    };
    let (soft, _) = level(0.0);
    let (loud, pk) = level(1.0);
    assert!(soft > 1e-3 && loud > soft * 2.0, "soft {soft} loud {loud}");
    assert!(pk <= 0.36, "peak {pk} over the recipe's 0.35");
    // Releasing fades it out.
    let mut c = ChargeSynth::new();
    c.set_power(Some(1.0));
    let mut out = vec![0.0f32; 9600];
    c.fill(&mut out, 1.0);
    c.set_power(None);
    let mut out = vec![0.0f32; 48_000];
    c.fill(&mut out, 1.0);
    assert!(peak(&out[24_000..]) < 1e-4);
}
