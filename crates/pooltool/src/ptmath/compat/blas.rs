//! The BLAS calls behind `np.dot` / `@`, for the sizes pooltool uses.
//!
//! No Python original. NumPy and numba hand `np.dot` to the OpenBLAS that ships
//! with the wheels (scipy-openblas 0.3.x). Its kernels sum in an order of their
//! own and use fused multiply-add, so a naive loop disagrees with them in the last
//! bit about one time in five. The functions here reproduce the arithmetic of the
//! kernels OpenBLAS selects on x86-64 CPUs with AVX2 and FMA (the `HASWELL` kernels
//! also used for Raptor Lake: measured on an Intel Core i9-14900HX), written with
//! `f64::mul_add`, which is a correctly rounded fused multiply-add on every
//! platform (hardware FMA where available, an exact software routine otherwise).
//!
//! Each function states which Python call it replaces and how it was verified
//! against NumPy 2.3.5 / numba 0.62.1. Kernels for other CPUs (AVX-512, Zen,
//! Apple's Accelerate on macOS arm64) sum differently; results from those machines
//! can differ from these in the last bit.

/// `np.dot(x, y)` for two 1-D arrays (`cblas_ddot`, OpenBLAS `ddot.c` with the
/// Haswell micro-kernel).
///
/// Blocks of 16 elements go through four 4-lane FMA accumulators that are reduced
/// pairwise at the end; the remaining `n % 16` elements are added one by one with an
/// ordinary (unfused) multiply and add. For `n < 16` this is the plain sequential
/// sum `(x0*y0 + x1*y1) + x2*y2 ...`. Matches NumPy and numba bit for bit for
/// `n = 1..=69, 100, 129, 257, 1000, 9999` (300 random cases each). OpenBLAS splits
/// vectors above 10000 elements over threads; that is not reproduced.
pub fn ddot(x: &[f64], y: &[f64]) -> f64 {
    let n = x.len().min(y.len());
    let n1 = n & !15;
    let mut dot = 0.0;
    if n1 > 0 {
        let mut acc = [[0.0f64; 4]; 4];
        for i in (0..n1).step_by(16) {
            for (r, lanes) in acc.iter_mut().enumerate() {
                for (l, lane) in lanes.iter_mut().enumerate() {
                    let k = i + 4 * r + l;
                    *lane = x[k].mul_add(y[k], *lane);
                }
            }
        }
        // vextractf128 + vaddpd per accumulator, then pairwise, then vhaddpd
        let h: [[f64; 2]; 4] =
            std::array::from_fn(|r| [acc[r][0] + acc[r][2], acc[r][1] + acc[r][3]]);
        let s0 = (h[0][0] + h[1][0]) + (h[2][0] + h[3][0]);
        let s1 = (h[0][1] + h[1][1]) + (h[2][1] + h[3][1]);
        dot = s0 + s1;
    }
    for i in n1..n {
        dot += y[i] * x[i];
    }
    dot
}

/// `np.dot(m, v)` / `m @ v` for a C-contiguous 3x3 matrix and a 3-vector
/// (`cblas_dgemv`, OpenBLAS `dgemv_t.c`, the `m == 3` tail path).
///
/// Each output element is `y += a0*x0 + a1*x1 + a2*x2` with `y` starting at zero;
/// the C compiler fused it to `fma(a2, x2, fma(a0, x0, a1*x1))`. Matches NumPy
/// `m @ v`, numba `np.dot(m, v)` and scipy's `Rotation.apply` in 50000/50000 random
/// cases (inputs spanning six orders of magnitude).
pub fn dgemv_3x3(m: &[[f64; 3]; 3], v: &[f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| {
        let row = &m[i];
        0.0 + row[2].mul_add(v[2], row[0].mul_add(v[0], row[1] * v[1]))
    })
}

/// `np.dot(a, b)` for two 3x3 matrices (`cblas_dgemm`, OpenBLAS Haswell kernel).
///
/// The micro-kernel accumulates over the inner index with FMA, starting from zero:
/// `fma(a2, b2, fma(a1, b1, a0*b0))`. Matches NumPy and numba for C- and
/// F-contiguous operands (`rvw.T`) in 450000/450000 random elements.
///
/// Matrices are indexed `[row][column]` in the mathematical sense, whatever their
/// memory layout was in NumPy.
pub fn dgemm_3x3(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let mut acc = 0.0;
            for k in 0..3 {
                acc = a[i][k].mul_add(b[k][j], acc);
            }
            acc
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_dot_products_are_sequential() {
        let x = [0.1, 0.2, 0.3];
        let y = [0.4, 0.5, 0.6];
        assert_eq!(ddot(&x, &y), (0.1 * 0.4 + 0.2 * 0.5) + 0.3 * 0.6);
    }

    #[test]
    fn dot_product_of_a_full_block_uses_four_fma_accumulators() {
        // NumPy 2.3.5: np.dot(np.arange(1, 17) * 0.1, np.arange(16, 0, -1) * 0.37)
        // is 30.192, while the sequential sum is 30.191999999999997
        let x: Vec<f64> = (1..=16).map(|i| i as f64 * 0.1).collect();
        let y: Vec<f64> = (1..=16).rev().map(|i| i as f64 * 0.37).collect();
        assert_eq!(ddot(&x, &y), 30.192);

        // 20 elements: one block of 16 and a tail of 4 added one by one
        let x: Vec<f64> = (1..=20).map(|i| i as f64 * 0.1).collect();
        let y: Vec<f64> = (1..=20).rev().map(|i| i as f64 * 0.37).collect();
        assert_eq!(ddot(&x, &y), 56.98);
    }

    #[test]
    fn matrix_vector_product_of_identity_is_exact() {
        let eye = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let v = [0.1, -2.5, 1e300];
        assert_eq!(dgemv_3x3(&eye, &v), v);
        assert_eq!(dgemm_3x3(&eye, &eye), eye);
    }
}
