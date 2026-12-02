//! A minimal reader for NumPy `.npy` files (format versions 1 to 3), enough for the
//! C-ordered `float64`, `complex128` and `int64` arrays of the upstream test data.

use std::path::Path;

use num_complex::Complex64;

/// An array read from a `.npy` file.
pub struct Npy {
    pub shape: Vec<usize>,
    descr: String,
    data: Vec<u8>,
}

impl Npy {
    pub fn load(path: &Path) -> Npy {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(
            &bytes[..6],
            b"\x93NUMPY",
            "{}: not an npy file",
            path.display()
        );
        let major = bytes[6];
        let (header_len, header_start) = match major {
            1 => (u16::from_le_bytes([bytes[8], bytes[9]]) as usize, 10),
            2 | 3 => (
                u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize,
                12,
            ),
            v => panic!("unsupported npy version {v}"),
        };
        let header = std::str::from_utf8(&bytes[header_start..header_start + header_len])
            .expect("npy header is ASCII");
        assert!(
            header.contains("'fortran_order': False"),
            "only C-ordered arrays are supported: {header}"
        );
        let descr = field(header, "'descr': '", '\'');
        let shape_text = field(header, "'shape': (", ')');
        let shape = shape_text
            .split(',')
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().parse().expect("shape entry"))
            .collect();
        Npy {
            shape,
            descr,
            data: bytes[header_start + header_len..].to_vec(),
        }
    }

    pub fn to_f64(&self) -> Vec<f64> {
        assert_eq!(self.descr, "<f8");
        self.data
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| f64::from_le_bytes(*c))
            .collect()
    }

    pub fn to_i64(&self) -> Vec<i64> {
        assert_eq!(self.descr, "<i8");
        self.data
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| i64::from_le_bytes(*c))
            .collect()
    }

    /// The values as complex numbers: `complex128` data as is, `float64` data (the
    /// real-valued ground-truth roots) promoted with a zero imaginary part, the way
    /// NumPy promotes it when mixed with complex arrays.
    pub fn to_complex(&self) -> Vec<Complex64> {
        match self.descr.as_str() {
            "<c16" => self
                .data
                .as_chunks::<16>()
                .0
                .iter()
                .map(|c| {
                    let (re, im) = c.split_at(8);
                    Complex64::new(
                        f64::from_le_bytes(re.try_into().unwrap()),
                        f64::from_le_bytes(im.try_into().unwrap()),
                    )
                })
                .collect(),
            "<f8" => self
                .to_f64()
                .into_iter()
                .map(|x| Complex64::new(x, 0.0))
                .collect(),
            other => panic!("cannot read {other} as complex"),
        }
    }

    /// A 2D `float64` array as rows of `N`.
    pub fn rows_f64<const N: usize>(&self) -> Vec<[f64; N]> {
        assert_eq!(self.shape.len(), 2);
        assert_eq!(self.shape[1], N);
        self.to_f64().as_chunks::<N>().0.to_vec()
    }

    /// A 2D `complex128` array as rows of `N`.
    pub fn rows_complex<const N: usize>(&self) -> Vec<[Complex64; N]> {
        assert_eq!(self.shape.len(), 2);
        assert_eq!(self.shape[1], N);
        self.to_complex().as_chunks::<N>().0.to_vec()
    }
}

fn field(header: &str, start: &str, end: char) -> String {
    let from = header
        .find(start)
        .unwrap_or_else(|| panic!("no {start} in {header}"))
        + start.len();
    let len = header[from..].find(end).expect("closing delimiter");
    header[from..from + len].to_string()
}

#[test]
fn reads_the_upstream_data_files() {
    let dir = super::helpers::data_dir();
    let coeffs = Npy::load(&dir.join("quartic_coeffs.npy"));
    assert_eq!(coeffs.shape, vec![1000, 5]);
    let roots = Npy::load(&dir.join("quartic_coeffs.roots.npy"));
    assert_eq!(roots.shape, vec![1000, 4]);
    assert_eq!(roots.descr, "<f8");
    assert_eq!(roots.to_complex().len(), 4000);
    let c_roots = Npy::load(&dir.join("1010_reference_coeffs.roots.npy"));
    assert_eq!(c_roots.descr, "<c16");
    assert_eq!(c_roots.shape, vec![1000, 4]);
    let cases = Npy::load(&dir.join("hard_quartic_coeffs.cases.npy"));
    assert_eq!(cases.shape, vec![1000]);
    assert!(cases.to_i64().iter().all(|c| (0..6).contains(c)));
}
