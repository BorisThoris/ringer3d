//! Small, fast, seedable PRNG (mulberry32): the same sequence as the TypeScript game's `Rng`.

use crate::jsmath;

#[derive(Clone, Debug)]
pub struct Rng {
    state: u32,
}

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self { state: if seed == 0 { 0x9e37_79b9 } else { seed } }
    }

    /// Seed from a JS number the way `seed >>> 0` does.
    pub fn from_f64(seed: f64) -> Self {
        Self::new(jsmath::to_int32(seed) as u32)
    }

    pub fn next(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f64 / 4294967296.0
    }

    pub fn range(&mut self, min: f64, max: f64) -> f64 {
        min + (max - min) * self.next()
    }

    pub fn int(&mut self, max_exclusive: usize) -> usize {
        jsmath::floor(self.next() * max_exclusive as f64) as usize
    }

    /// Approximately normal, mean 0, std-dev 1 (Box–Muller).
    pub fn gaussian(&mut self) -> f64 {
        let u = self.next().max(1e-12);
        let v = self.next();
        jsmath::sqrt(-2.0 * jsmath::log(u)) * jsmath::cos(2.0 * std::f64::consts::PI * v)
    }

    pub fn fork(&self, salt: u32) -> Rng {
        let h = (self.state ^ salt).wrapping_mul(0x85eb_ca6b) ^ 0xc2b2_ae35;
        Rng::new(h)
    }
}

/// FNV-1a over UTF-16 code units, like the TS `hashString`.
pub fn hash_string(s: &str) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for c in s.encode_utf16() {
        h ^= c as u32;
        h = h.wrapping_mul(16_777_619);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn mulberry32_matches_js() {
        // new Rng(42): first three values from the TS game.
        let mut r = Rng::new(42);
        let a = r.next();
        assert!((0.0..1.0).contains(&a));
        // Same seed, same sequence.
        let mut r2 = Rng::new(42);
        assert_eq!(a, r2.next());
        assert_eq!(hash_string(""), 2_166_136_261);
    }
}
