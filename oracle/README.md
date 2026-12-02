# The oracle

The oracle runs the **real Python pooltool** at the pinned upstream commit (`UPSTREAM.md`:
`05297116b4972486ee3faa72eecb47891231554f`, pooltool-billiards 0.6.0) and writes reference data to
`fixtures/`. The Rust tests compare against that data. This directory is the only place where Python is
used. Description of the data: `fixtures/README.md`; list of files: `fixtures/INVENTORY.md`.

## What the oracle never does

pooltool writes config files into the user's home at import time (`~/.config/pooltool/general.yaml`,
`physics/resolver.yaml`). Other pooltool installations share that directory, so the oracle must not touch it.
`run.ps1` / `run.sh` start Python with `HOME`, `USERPROFILE`, `APPDATA`, `LOCALAPPDATA` and the `XDG_*`
variables pointing into `oracle/.home` (git-ignored), and `oracle_env.py` checks, before pooltool is
imported, that `Path.home()` really is `oracle/.home` and that `<home>/.config/pooltool` is inside it.
If not, the process stops with exit code 3. **Always start the oracle through the runner**, never with
the venv's `python.exe` directly.

The runner also sets `OPENBLAS_NUM_THREADS`, `OMP_NUM_THREADS`, `MKL_NUM_THREADS`, `NUMBA_NUM_THREADS`
and `VECLIB_MAXIMUM_THREADS` to 1, `PYTHONHASHSEED=0`, `PYTHONUTF8=1`, `PYTHONNOUSERSITE=1`, and keeps the
numba cache in `oracle/.home/.numba_cache`. The first run after a new environment compiles numba
(20 to 40 s extra).

## Setup

Needs Python 3.10 to 3.13 (pooltool 0.6.0 requires `>=3.10,<3.14`), git, and network access once.

Windows (PowerShell):

```powershell
.\oracle\setup.ps1                # installs oracle/requirements.lock.txt into oracle/.venv
.\oracle\setup.ps1 -Python "C:\Python312\python.exe"
.\oracle\setup.ps1 -Unlocked      # resolve afresh and rewrite the lock (then regenerate the fixtures!)
```

Linux and macOS:

```bash
oracle/setup.sh                   # PYTHON=python3.12 oracle/setup.sh to choose the interpreter
oracle/setup.sh --unlocked
```

Both create `oracle/.venv`, install pooltool from `git+https://github.com/ekiefl/pooltool@<full sha>`
(Windows and Linux add `--extra-index-url https://archive.panda3d.org/simple/` for the panda3d build that
pooltool needs; on macOS panda3d comes from PyPI), pin the resolved versions in
`oracle/requirements.lock.txt`, fetch the upstream `tests/` directory at the pinned commit into
`oracle/.upstream/` (`fetch_upstream.py`; set `ORACLE_UPSTREAM_TESTS=<path to an existing tests/>` to skip
the download) and run `verify_env.py`, which prints the redirect and all versions and fails if pooltool is not
at the pinned commit.

## Running

Windows:

```powershell
.\oracle\run.ps1 oracle\gen_all.py                      # regenerate fixtures/ (about 30 s)
.\oracle\run.ps1 oracle\gen_all.py --only ptmath rules  # a subset (names below)
.\oracle\run.ps1 oracle\gen_all.py --out C:\somewhere   # write elsewhere
.\oracle\run.ps1 oracle\check.py                        # determinism + equality with the committed fixtures
.\oracle\run.ps1 oracle\verify_stepwise.py fixtures     # replay the stepwise data with pooltool itself
```

Linux and macOS: the same with `oracle/run.sh oracle/gen_all.py` etc.

Generators (`--only` names): `ptmath`, `physics`, `detect`, `resolve`, `objects`, `simulation`, `rules`,
`playback`, `layouts`, `serialization`, `upstream_tests`, `inventory` (last; writes `INVENTORY.md` and copies
`fixtures_readme.md` to `fixtures/README.md`). A generator is a module `gen_*.py` with `generate(out: Path)`.
Everything random is seeded (`random.seed`, `np.random.seed`, or `numpy.random.default_rng(crc32(name))`),
so the output does not depend on the order or on the other generators.

## Checking determinism

`check.py` starts two separate generator processes, writes to `oracle/out/check_1` and `check_2`
(git-ignored), and compares them byte for byte; then it compares run 1 with `fixtures/`. Exit code 0 means
identical. On another OS or another numpy/numba build use `--approx` (relative tolerance 1e-12, `--rtol`,
`--atol`), because the numba code calls the platform's libm and may differ in the last bits. The committed
data is the Windows result. `--no-committed` skips the comparison with `fixtures/`; `--only <names>` limits
the generators.

## Files

| file | purpose |
|---|---|
| `setup.ps1`, `setup.sh` | create `.venv`, install the lock, fetch upstream tests, verify |
| `run.ps1`, `run.sh` | run a script with the isolated home and single-threaded libraries |
| `oracle_env.py` | isolation check, imported by `common.py` before pooltool |
| `verify_env.py`, `make_lock.py`, `fetch_upstream.py` | environment check, lock writer, upstream tests download |
| `common.py` | encoding of pooltool objects, writers, random scene builders |
| `gen_*.py`, `gen_all.py` | the generators |
| `check.py` | determinism and consistency check |
| `verify_stepwise.py` | replays `fixtures/simulation` with pooltool and counts exact matches |
| `fixtures_readme.md` | source of `fixtures/README.md` |

Git-ignored: `oracle/.venv`, `oracle/.home`, `oracle/.upstream`, `oracle/out`.

## Adding or changing data

1. Change or add a `gen_*.py` (and register it in `gen_all.py`).
2. `run.ps1 oracle\gen_all.py`, then `run.ps1 oracle\check.py`.
3. Update `oracle/fixtures_readme.md` if a format changed; commit generator and fixtures together.
4. Keep `fixtures/` under 40 MB and every file under 8 MB (`gen_inventory.py` prints the total).

Moving the upstream pin: follow `UPSTREAM.md`; change `UPSTREAM_SHA` in `oracle_env.py`, `setup.ps1`,
`setup.sh`, `fetch_upstream.py`, run `setup.* --unlocked`, regenerate, and review the fixture diff.

## Cross-platform status

Developed and run on Windows 11 (Python 3.13.7). `setup.sh`/`run.sh` follow the same steps but have not been
executed on Linux or macOS by the author of this package; the CI job that runs `oracle/setup.sh` and
`check.py --approx` on those systems is the first real test.
