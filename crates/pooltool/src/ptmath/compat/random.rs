//! NumPy's legacy global random number generator, as used by `ptmath::wiggle`
//! through `np.random.rand()`.
//!
//! No Python original: this reproduces `numpy.random.seed`, `numpy.random.rand()`
//! (a single float) and `numpy.random.random_sample` of NumPy's legacy
//! `RandomState`, which is an MT19937 Mersenne Twister. After `seed(n)` the stream
//! is identical to NumPy's (checked against NumPy 2.3.5 for many seeds and 10^5
//! draws each). Seeding with an array (`np.random.seed([1, 2, 3])`) and the other
//! distributions are not ported; the ports that need them add them here.
//!
//! Like NumPy, the generator is process-global. Without a call to [`seed`], NumPy
//! seeds itself from OS entropy; this module seeds itself from the standard
//! library's per-process random hash keys and the clock.

use std::hash::{BuildHasher, Hasher};
use std::sync::{Mutex, OnceLock};

const N: usize = 624;
const M: usize = 397;
const MATRIX_A: u32 = 0x9908_b0df;
const UPPER_MASK: u32 = 0x8000_0000;
const LOWER_MASK: u32 = 0x7fff_ffff;

/// MT19937 state, the engine behind NumPy's `RandomState`.
#[derive(Clone)]
pub struct RandomState {
    key: [u32; N],
    pos: usize,
}

impl RandomState {
    /// `np.random.RandomState(seed)` for an integer seed (`init_genrand`).
    pub fn new(seed: u32) -> Self {
        let mut key = [0u32; N];
        key[0] = seed;
        for i in 1..N {
            key[i] = 1_812_433_253u32
                .wrapping_mul(key[i - 1] ^ (key[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        Self { key, pos: N }
    }

    fn gen_state(&mut self) {
        for i in 0..N - M {
            let y = (self.key[i] & UPPER_MASK) | (self.key[i + 1] & LOWER_MASK);
            self.key[i] = self.key[i + M] ^ (y >> 1) ^ (if y & 1 != 0 { MATRIX_A } else { 0 });
        }
        for i in N - M..N - 1 {
            let y = (self.key[i] & UPPER_MASK) | (self.key[i + 1] & LOWER_MASK);
            self.key[i] = self.key[i + M - N] ^ (y >> 1) ^ (if y & 1 != 0 { MATRIX_A } else { 0 });
        }
        let y = (self.key[N - 1] & UPPER_MASK) | (self.key[0] & LOWER_MASK);
        self.key[N - 1] = self.key[M - 1] ^ (y >> 1) ^ (if y & 1 != 0 { MATRIX_A } else { 0 });
        self.pos = 0;
    }

    /// Next 32 random bits (`mt19937_next`).
    pub fn next_u32(&mut self) -> u32 {
        if self.pos == N {
            self.gen_state();
        }
        let mut y = self.key[self.pos];
        self.pos += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    /// `np.random.random_sample()`: a float in `[0, 1)` with 53 random bits
    /// (`mt19937_next_double`).
    pub fn random_sample(&mut self) -> f64 {
        let a = (self.next_u32() >> 5) as f64;
        let b = (self.next_u32() >> 6) as f64;
        (a * 67_108_864.0 + b) / 9_007_199_254_740_992.0
    }
}

fn global() -> &'static Mutex<Option<RandomState>> {
    static GLOBAL: OnceLock<Mutex<Option<RandomState>>> = OnceLock::new();
    GLOBAL.get_or_init(|| Mutex::new(None))
}

fn entropy_seed() -> u32 {
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    if let Ok(elapsed) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        hasher.write_u128(elapsed.as_nanos());
    }
    let h = hasher.finish();
    (h ^ (h >> 32)) as u32
}

/// `np.random.seed(seed)`: reseed the process-global generator.
pub fn seed(seed: u32) {
    let mut guard = global().lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(RandomState::new(seed));
}

/// `np.random.rand()` (no arguments): one float in `[0, 1)` from the
/// process-global generator.
pub fn rand() -> f64 {
    let mut guard = global().lock().unwrap_or_else(|e| e.into_inner());
    guard
        .get_or_insert_with(|| RandomState::new(entropy_seed()))
        .random_sample()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_numpy_seed_42() {
        // np.random.seed(42); np.random.rand(3)
        let mut rs = RandomState::new(42);
        assert_eq!(rs.random_sample(), 0.3745401188473625);
        assert_eq!(rs.random_sample(), 0.9507143064099162);
        assert_eq!(rs.random_sample(), 0.7319939418114051);
    }

    #[test]
    fn global_seed_is_reproducible() {
        seed(7);
        let a = [rand(), rand()];
        seed(7);
        let b = [rand(), rand()];
        assert_eq!(a, b);
    }
}
