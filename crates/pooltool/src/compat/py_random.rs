//! No Python original: the `random` module: `seed(int)`, `random()`, `choice`, `_randbelow`, `getrandbits`.
//!
//! Work package C02 (see `port/packages.md`).
//!
//! CPython 3.13's `random.Random` is an MT19937 Mersenne Twister
//! (`Modules/_randommodule.c`). An integer seed is *not* fed to `init_genrand`
//! as numpy's legacy `RandomState` does: its absolute value is split into
//! 32-bit words (least significant first) and passed to `init_by_array`, so
//! `random.seed(n)` and `np.random.seed(n)` give different streams. The module
//! functions of `random` share one process-global generator (as here, behind a
//! `Mutex`, CONTRACT.md 2.12); [`Random`] is the generator itself for code that
//! needs its own.
//!
//! Draws used by pooltool: `random.seed(seed)` and `random.choice(list)` in
//! `layouts.py::generate_layout`. `choice` goes through `_randbelow(n)`, which
//! draws `getrandbits(n.bit_length())` until the value is below `n`
//! (rejection), so a failed draw consumes 32 bits and later draws stay aligned
//! with Python's stream (CONTRACT.md 5.5).

use std::hash::{BuildHasher, Hasher};
use std::sync::{Mutex, OnceLock};

use crate::error::{Error, Result};

const N: usize = 624;
const M: usize = 397;
const MATRIX_A: u32 = 0x9908_b0df;
const UPPER_MASK: u32 = 0x8000_0000;
const LOWER_MASK: u32 = 0x7fff_ffff;

/// CPython's `random.Random` (MT19937 with `init_by_array` seeding).
#[derive(Clone)]
pub struct Random {
    mt: [u32; N],
    index: usize,
}

impl Random {
    /// `random.Random(a)` for an integer seed: `init_by_array` with the 32-bit
    /// words of `abs(a)` (one zero word for `a == 0`).
    pub fn new(a: i128) -> Self {
        let mut r = Self {
            mt: [0; N],
            index: N,
        };
        r.seed(a);
        r
    }

    /// `random.Random()`: seeded from the operating system's entropy (here the
    /// standard library's per-process hash keys and the clock, 624 words).
    pub fn from_entropy() -> Self {
        let mut r = Self {
            mt: [0; N],
            index: N,
        };
        r.seed_from_entropy();
        r
    }

    /// `random.seed(None)`.
    pub fn seed_from_entropy(&mut self) {
        let state = std::hash::RandomState::new();
        let mut key = [0u32; N];
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        for (i, word) in key.iter_mut().enumerate() {
            let mut h = state.build_hasher();
            h.write_usize(i);
            h.write_u128(nanos);
            let v = h.finish();
            *word = (v ^ (v >> 32)) as u32;
        }
        self.seed_key(&key);
    }

    /// `random.seed(a)` for an integer `a`: `n = abs(a)`, split into 32-bit
    /// words from the right, `init_by_array(key, max(1, words))`.
    pub fn seed(&mut self, a: i128) {
        let n = a.unsigned_abs();
        let bits = 128 - n.leading_zeros() as usize;
        let keyused = if bits == 0 { 1 } else { (bits - 1) / 32 + 1 };
        let key: Vec<u32> = (0..keyused).map(|i| (n >> (32 * i)) as u32).collect();
        self.seed_key(&key);
    }

    /// `init_by_array(init_key)` of `_randommodule.c` (an empty key is treated
    /// as one zero word, like `random.seed(0)`).
    pub fn seed_key(&mut self, init_key: &[u32]) {
        let zero = [0u32];
        let init_key = if init_key.is_empty() {
            &zero[..]
        } else {
            init_key
        };
        self.init_genrand(19650218);
        let key_length = init_key.len();
        let mt = &mut self.mt;
        let (mut i, mut j) = (1usize, 0usize);
        let mut k = N.max(key_length);
        while k > 0 {
            let prev = mt[i - 1];
            mt[i] = (mt[i] ^ ((prev ^ (prev >> 30)).wrapping_mul(1664525)))
                .wrapping_add(init_key[j])
                .wrapping_add(j as u32); // non linear
            i += 1;
            j += 1;
            if i >= N {
                mt[0] = mt[N - 1];
                i = 1;
            }
            if j >= key_length {
                j = 0;
            }
            k -= 1;
        }
        k = N - 1;
        while k > 0 {
            let prev = mt[i - 1];
            mt[i] =
                (mt[i] ^ ((prev ^ (prev >> 30)).wrapping_mul(1566083941))).wrapping_sub(i as u32); // non linear
            i += 1;
            if i >= N {
                mt[0] = mt[N - 1];
                i = 1;
            }
            k -= 1;
        }
        mt[0] = 0x8000_0000; // MSB is 1; assuring non-zero initial array
    }

    fn init_genrand(&mut self, s: u32) {
        self.mt[0] = s;
        for i in 1..N {
            self.mt[i] = 1_812_433_253u32
                .wrapping_mul(self.mt[i - 1] ^ (self.mt[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        self.index = N;
    }

    /// `genrand_uint32`: the next 32 random bits.
    pub fn genrand_uint32(&mut self) -> u32 {
        if self.index >= N {
            let mt = &mut self.mt;
            for kk in 0..N - M {
                let y = (mt[kk] & UPPER_MASK) | (mt[kk + 1] & LOWER_MASK);
                mt[kk] = mt[kk + M] ^ (y >> 1) ^ (if y & 1 != 0 { MATRIX_A } else { 0 });
            }
            for kk in N - M..N - 1 {
                let y = (mt[kk] & UPPER_MASK) | (mt[kk + 1] & LOWER_MASK);
                mt[kk] = mt[kk + M - N] ^ (y >> 1) ^ (if y & 1 != 0 { MATRIX_A } else { 0 });
            }
            let y = (mt[N - 1] & UPPER_MASK) | (mt[0] & LOWER_MASK);
            mt[N - 1] = mt[M - 1] ^ (y >> 1) ^ (if y & 1 != 0 { MATRIX_A } else { 0 });
            self.index = 0;
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    /// `random.random()`: a float in `[0, 1)` with 53 random bits,
    /// `(a * 67108864.0 + b) * (1.0 / 9007199254740992.0)`.
    pub fn random(&mut self) -> f64 {
        let a = (self.genrand_uint32() >> 5) as f64;
        let b = (self.genrand_uint32() >> 6) as f64;
        (a * 67108864.0 + b) * (1.0 / 9007199254740992.0)
    }

    /// `random.getrandbits(k)` as 32-bit words, least significant first
    /// (`ceil(k / 32)` words; empty for `k == 0`). A negative `k` is
    /// `ValueError`.
    pub fn getrandbits_words(&mut self, k: i64) -> Result<Vec<u32>> {
        if k < 0 {
            return Err(Error::Value("number of bits must be non-negative".into()));
        }
        if k == 0 {
            return Ok(Vec::new());
        }
        if k <= 32 {
            // fast path
            return Ok(vec![self.genrand_uint32() >> (32 - k)]);
        }
        let words = ((k - 1) / 32 + 1) as usize;
        let mut remaining = k;
        let mut out = Vec::with_capacity(words);
        for _ in 0..words {
            let mut r = self.genrand_uint32();
            if remaining < 32 {
                r >>= 32 - remaining; // drop least significant bits
            }
            out.push(r);
            remaining -= 32;
        }
        Ok(out)
    }

    /// `random.getrandbits(k)` for `k <= 64`. A negative `k` is `ValueError`;
    /// for larger `k` use [`Random::getrandbits_words`].
    pub fn getrandbits(&mut self, k: i64) -> Result<u64> {
        if k > 64 {
            return Err(Error::Value(
                "getrandbits: k > 64 does not fit a u64, use getrandbits_words".into(),
            ));
        }
        let words = self.getrandbits_words(k)?;
        Ok(words
            .iter()
            .enumerate()
            .fold(0u64, |acc, (i, &w)| acc | (u64::from(w) << (32 * i))))
    }

    /// `random.Random._randbelow(n)` (`_randbelow_with_getrandbits`): an int in
    /// `[0, n)`, drawing `getrandbits(n.bit_length())` until it is below `n`.
    /// Python loops forever for `n == 0`; this returns a `ValueError`.
    pub fn randbelow(&mut self, n: u64) -> Result<u64> {
        if n == 0 {
            return Err(Error::Value(
                "_randbelow(0) never terminates in CPython".into(),
            ));
        }
        let k = i64::from(64 - n.leading_zeros());
        let mut r = self.getrandbits(k)?;
        while r >= n {
            r = self.getrandbits(k)?;
        }
        Ok(r)
    }

    /// `random.randrange(stop)`: `_randbelow(stop)` for `stop > 0`, else
    /// `ValueError("empty range for randrange()")`.
    pub fn randrange(&mut self, stop: i64) -> Result<u64> {
        if stop > 0 {
            self.randbelow(stop as u64)
        } else {
            Err(Error::Value("empty range for randrange()".into()))
        }
    }

    /// `random.choice(seq)`: `seq[_randbelow(len(seq))]`; an empty sequence is
    /// `IndexError("Cannot choose from an empty sequence")`.
    pub fn choice<'a, T>(&mut self, seq: &'a [T]) -> Result<&'a T> {
        if seq.is_empty() {
            return Err(Error::Index("Cannot choose from an empty sequence".into()));
        }
        let i = self.randbelow(seq.len() as u64)?;
        Ok(&seq[i as usize])
    }
}

fn global() -> &'static Mutex<Random> {
    static GLOBAL: OnceLock<Mutex<Random>> = OnceLock::new();
    GLOBAL.get_or_init(|| Mutex::new(Random::from_entropy()))
}

fn with_global<R>(f: impl FnOnce(&mut Random) -> R) -> R {
    let mut guard = global().lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

/// `random.seed(a)` on the process-global generator.
pub fn seed(a: i128) {
    with_global(|r| r.seed(a));
}

/// `random.seed(None)`: reseed the process-global generator from entropy.
pub fn seed_from_entropy() {
    with_global(|r| r.seed_from_entropy());
}

/// `random.random()` on the process-global generator.
pub fn random() -> f64 {
    with_global(|r| r.random())
}

/// `random.getrandbits(k)` (`k <= 64`) on the process-global generator.
pub fn getrandbits(k: i64) -> Result<u64> {
    with_global(|r| r.getrandbits(k))
}

/// `random.getrandbits(k)` as 32-bit words on the process-global generator.
pub fn getrandbits_words(k: i64) -> Result<Vec<u32>> {
    with_global(|r| r.getrandbits_words(k))
}

/// `random._inst._randbelow(n)` on the process-global generator.
pub fn randbelow(n: u64) -> Result<u64> {
    with_global(|r| r.randbelow(n))
}

/// `random.randrange(stop)` on the process-global generator.
pub fn randrange(stop: i64) -> Result<u64> {
    with_global(|r| r.randrange(stop))
}

/// `random.choice(seq)` on the process-global generator; the element is
/// cloned out of the slice.
pub fn choice<T: Clone>(seq: &[T]) -> Result<T> {
    with_global(|r| r.choice(seq).cloned())
}

/// The index `random.choice` picks from a sequence of `len` elements.
pub fn choice_index(len: usize) -> Result<usize> {
    if len == 0 {
        return Err(Error::Index("Cannot choose from an empty sequence".into()));
    }
    with_global(|r| r.randbelow(len as u64)).map(|i| i as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_cpython_seed_0() {
        // random.seed(0); [random.random() for _ in range(3)]
        let mut r = Random::new(0);
        assert_eq!(r.random(), 0.8444218515250481);
        assert_eq!(r.random(), 0.7579544029403025);
        assert_eq!(r.random(), 0.420571580830845);
    }

    #[test]
    fn getrandbits_matches_cpython_seed_0() {
        // random.seed(0); [random.getrandbits(32) for _ in range(3)]
        let mut r = Random::new(0);
        assert_eq!(r.getrandbits(32).unwrap(), 3626764237);
        assert_eq!(r.getrandbits(32).unwrap(), 1654615998);
        assert_eq!(r.getrandbits(32).unwrap(), 3255389356);
    }

    #[test]
    fn seed_sign_is_ignored() {
        let mut a = Random::new(-42);
        let mut b = Random::new(42);
        assert_eq!(a.random(), b.random());
    }

    #[test]
    fn global_seed_is_reproducible() {
        seed(5);
        let a = [random(), random()];
        seed(5);
        assert_eq!(a, [random(), random()]);
    }

    #[test]
    fn errors() {
        let mut r = Random::new(1);
        assert_eq!(r.getrandbits(-1).unwrap_err().python_name(), "ValueError");
        assert_eq!(r.randrange(0).unwrap_err().python_name(), "ValueError");
        assert_eq!(r.choice::<u8>(&[]).unwrap_err().python_name(), "IndexError");
        assert_eq!(r.getrandbits(0).unwrap(), 0);
        assert_eq!(r.getrandbits_words(65).unwrap().len(), 3);
    }

    #[test]
    fn rejection_consumes_draws() {
        // _randbelow(5) draws 3 bits until the value is below 5: the stream
        // after a choice among 5 depends on how many draws were rejected
        let mut a = Random::new(3);
        let mut b = Random::new(3);
        let i = a.randbelow(5).unwrap();
        let mut draws = 1;
        let mut r = b.getrandbits(3).unwrap();
        while r >= 5 {
            r = b.getrandbits(3).unwrap();
            draws += 1;
        }
        assert_eq!(r, i);
        assert!(draws >= 1);
        assert_eq!(a.random(), b.random());
    }
}
