//! Render every sound to WAV files plus a contact sheet (markdown: duration, peak, RMS).
//! `cargo run -p ringer-audio --example render_all --release -- <out-dir>`
//! Writes files only; it never plays anything.

use ringer_audio::*;
use std::fmt::Write as _;

fn db(x: f32) -> String {
    if x <= 0.0 {
        "-inf".into()
    } else {
        format!("{:.1}", 20.0 * x.log10())
    }
}

fn main() {
    let dir = std::env::args()
        .nth(1)
        .expect("usage: render_all <out-dir>");
    std::fs::create_dir_all(&dir).unwrap();
    let mut sheet = String::from(
        "# Ringer 3D sounds (ringer-audio)\n\n48 kHz, 16-bit PCM. Peak/RMS in dBFS of the raw render (before volume sliders). Render ms: time to synthesise the one-shot once (this build, one core).\n\n| file | category | origin | duration s | peak dBFS | RMS dBFS | render ms |\n|---|---|---|---|---|---|---|\n",
    );
    let mut row = |name: &str, cat: &str, origin: &str, s: &[f32], ch: u16, ms: Option<f64>| {
        let path = format!("{dir}/{name}.wav");
        std::fs::write(&path, encode_wav_i16(s, ch, SAMPLE_RATE)).unwrap();
        let secs = s.len() as f64 / ch as f64 / SAMPLE_RATE as f64;
        let ms = ms.map_or("-".to_string(), |m| format!("{m:.2}"));
        writeln!(
            sheet,
            "| {name}.wav | {cat} | {origin} | {secs:.3} | {} | {} | {ms} |",
            db(peak(s)),
            db(rms(s))
        )
        .unwrap();
    };
    for ev in Sfx::catalog() {
        let origin = match ev {
            Sfx::Launch { .. } => "NEW",
            Sfx::Clack { .. } | Sfx::Chime(_) => "audio.ts",
            _ => "uiSounds.ts",
        };
        let t = std::time::Instant::now();
        let s = render(&ev);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        row(
            &ev.name(),
            &format!("{:?}", ev.category()),
            origin,
            &s,
            1,
            Some(ms),
        );
    }
    // Rolling: 3 s, speed ramps 0 -> 30 -> 0 (driven per 1/60 s frame as the game does).
    for s in Surface::ALL {
        let mut r = RollingSynth::new(1);
        r.set_surface(s);
        let mut out = vec![0.0f32; 3 * 48_000];
        for (f, chunk) in out.chunks_mut(800).enumerate() {
            let t = f as f64 / 60.0;
            r.set_speed(30.0 * (1.0 - (t - 1.5).abs() / 1.5).max(0.0));
            r.fill(chunk, 1.0);
        }
        row(
            &format!("roll-{}", s.name()),
            "Sfx",
            "audio.ts",
            &out,
            1,
            None,
        );
    }
    // Pad: 12 s excerpt of each mood (it is endless in game).
    for m in Mood::ALL {
        let mut p = PadSynth::new(m, 1);
        let mut out = vec![0.0f32; 12 * 48_000];
        p.fill(&mut out, 1.0);
        row(
            &format!("pad-{}", m.name()),
            "Music",
            "audio.ts",
            &out,
            1,
            None,
        );
    }
    // Charge hum: power climbs 0 -> 1 over 2 s, held 0.5 s, released (fades out), 3 s total.
    {
        let mut c = ChargeSynth::new();
        let mut out = vec![0.0f32; 3 * 48_000];
        for (f, chunk) in out.chunks_mut(800).enumerate() {
            let t = f as f64 / 60.0;
            c.set_power(if t < 2.5 {
                Some((t / 2.0).min(1.0))
            } else {
                None
            });
            c.fill(chunk, 1.0);
        }
        row(
            "charge-hum",
            "Sfx",
            "build_sprite.py (power law NEW)",
            &out,
            1,
            None,
        );
    }
    // A mixer demo: pad + rolling + a few hits and a capture, stereo, default volumes.
    let mut mx = Mixer::new(Volumes::default(), 7);
    mx.set_surface(Surface::Wood);
    mx.start_pad(Mood::Calm);
    let mut out = vec![0.0f32; 2 * 6 * 48_000];
    for (f, chunk) in out.chunks_mut(1600).enumerate() {
        let t = f as f64 / 60.0;
        let speed = if (1.0..3.5).contains(&t) {
            25.0 * (3.5 - t) / 2.5
        } else {
            0.0
        };
        mx.set_rolling(speed);
        match f {
            60 => {
                mx.trigger(
                    Sfx::Launch {
                        power: 0.9,
                        surface: Surface::Wood,
                    },
                    1.0,
                    0.0,
                );
            }
            90 => {
                mx.trigger(
                    Sfx::Clack {
                        strength: 1200.0,
                        kind: ContactKind::Marble,
                    },
                    1.0,
                    -0.4,
                );
                mx.trigger(Sfx::Ui(UiSound::Pop), 1.0, -0.4);
            }
            130 => {
                mx.trigger(
                    Sfx::Clack {
                        strength: 300.0,
                        kind: ContactKind::Kerb,
                    },
                    distance_gain(4.0, 1.0, 0.5),
                    0.6,
                );
            }
            200 => {
                mx.trigger(Sfx::Chime(Chime::Capture), 1.0, 0.0);
            }
            _ => {}
        }
        mx.fill_stereo(chunk);
    }
    row("mixer-demo", "mix", "audio.ts + new mixer", &out, 2, None);
    std::fs::write(format!("{dir}/contact-sheet.md"), sheet).unwrap();
    println!("wrote {dir}");
}
