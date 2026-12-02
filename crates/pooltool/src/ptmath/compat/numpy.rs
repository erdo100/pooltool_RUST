//! NumPy's own (non-BLAS) summation, as used by `np.add.reduce`.
//!
//! No Python original. `np.linalg.norm(x, axis=1)`, `x.sum(axis=1)` and the like add
//! the elements of a contiguous axis with NumPy's pairwise algorithm
//! (`pairwise_sum` in `numpy/_core/src/umath/loops_utils.h.src`): short runs
//! (fewer than 8) are summed left to right, longer ones with 8 interleaved
//! accumulators, and runs above 128 elements are split in two halves recursively.

/// Block size above which NumPy splits the sum recursively (`PW_BLOCKSIZE`).
const PW_BLOCKSIZE: usize = 128;

/// `np.add.reduce(a)` of a contiguous 1-D run of doubles.
///
/// Verified against NumPy 2.3.5 (`np.linalg.norm(x, axis=1)` on rows of 1 to 40
/// elements, 2000 random matrices each, see the handoff notes of the ptmath port).
pub fn pairwise_sum(a: &[f64]) -> f64 {
    let n = a.len();
    if n < 8 {
        // NumPy starts at -0.0 so that the sum of only negative zeros is -0.0
        let mut res = -0.0;
        for x in a {
            res += x;
        }
        res
    } else if n <= PW_BLOCKSIZE {
        let mut r: [f64; 8] = std::array::from_fn(|j| a[j]);
        let mut i = 8;
        while i < n - (n % 8) {
            for (j, rj) in r.iter_mut().enumerate() {
                *rj += a[i + j];
            }
            i += 8;
        }
        // ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]))
        let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        // do non multiple of 8 rest
        while i < n {
            res += a[i];
            i += 1;
        }
        res
    } else {
        // divide by two but avoid non-multiples of unroll factor
        let mut n2 = n / 2;
        n2 -= n2 % 8;
        pairwise_sum(&a[..n2]) + pairwise_sum(&a[n2..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_runs_are_left_to_right() {
        let a = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7];
        assert_eq!(pairwise_sum(&a), a.iter().fold(0.0, |s, x| s + x));
    }

    #[test]
    fn eight_or_more_elements_use_eight_accumulators() {
        // eight values: ((a0+a1)+(a2+a3)) + ((a4+a5)+(a6+a7))
        let a = [1e16, 1.0, -1e16, 1.0, 1.0, 1e16, 1.0, -1e16];
        assert_eq!(
            pairwise_sum(&a),
            ((1e16 + 1.0) + (-1e16 + 1.0)) + ((1.0 + 1e16) + (1.0 + -1e16))
        );
        assert_ne!(pairwise_sum(&a), a.iter().fold(0.0, |s, x| s + x));
    }

    #[test]
    fn negative_zeros_sum_to_negative_zero() {
        assert_eq!(pairwise_sum(&[-0.0, -0.0]).to_bits(), (-0.0f64).to_bits());
    }

    #[test]
    fn long_runs_split_in_halves() {
        let a: Vec<f64> = (0..300).map(|i| (i as f64).sin()).collect();
        let n2 = 150 - 150 % 8;
        assert_eq!(
            pairwise_sum(&a),
            pairwise_sum(&a[..n2]) + pairwise_sum(&a[n2..])
        );
    }
}
