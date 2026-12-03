# The oracle and the fixtures

The Rust port is correct when it gives the same numbers as the real pooltool. The
**oracle** (`oracle/`) runs the Python pooltool at the pinned commit
([`UPSTREAM.md`](../UPSTREAM.md)) and records inputs and outputs as **fixtures**
(`fixtures/`). The Rust tests read the fixtures; they never start Python. Python
appears nowhere else in the project.

The complete reference of the oracle is [`oracle/README.md`](../oracle/README.md); the
format of every fixture file is [`fixtures/README.md`](../fixtures/README.md) and the
list of files is [`fixtures/INVENTORY.md`](../fixtures/INVENTORY.md) (generated). This
page is the short version: when to use it and how.

## Do I need Python?

Only to **change** reference data: a new generator, a moved upstream pin, a new fixture
set for a new package. Building, running and testing the port needs only Rust, because the
fixtures are committed (about 38 MB in 880 files; the budget is 40 MB in total and 8 MB
per file).

## The isolation rule

pooltool writes its settings into `~/.config/pooltool` when it is imported. Other
pooltool installations share that directory, so the oracle must never touch it.
**Always start the oracle through the runner**, never with the venv's own `python`:

* `oracle/run.ps1` (Windows) and `oracle/run.sh` (Linux, macOS) point `HOME`,
  `USERPROFILE`, `APPDATA`, `LOCALAPPDATA` and the `XDG_*` variables at `oracle/.home`
  (git-ignored) for the child process only, and pin every thread pool to one thread
  (`OPENBLAS_NUM_THREADS`, `OMP_NUM_THREADS`, `MKL_NUM_THREADS`, `NUMBA_NUM_THREADS`,
  `VECLIB_MAXIMUM_THREADS`), `PYTHONHASHSEED=0`, `PYTHONUTF8=1`, `PYTHONNOUSERSITE=1`.
* `oracle/oracle_env.py` checks again, before pooltool is imported, that `Path.home()` is
  `oracle/.home`. If not, the process stops with exit code 3.

The Rust side has the mirror image: the port's own directory
(`~/.config/pooltool_rust`, or `$POOLTOOL_RUST_CONFIG_DIR`) and `testkit::isolate_config()`
at the start of every test that may touch a setting ([settings.md](settings.md)).

## Setup (once)

Python 3.10 to 3.13 (pooltool 0.6.0 requires `>=3.10,<3.14`), git, network access once.

Windows (PowerShell):

```powershell
.\oracle\setup.ps1                              # installs oracle/requirements.lock.txt into oracle/.venv
.\oracle\setup.ps1 -Python "C:\Python312\python.exe"
```

Linux and macOS:

```bash
oracle/setup.sh                                 # PYTHON=python3.12 oracle/setup.sh to choose the interpreter
```

Setup creates `oracle/.venv`, installs pooltool from
`git+https://github.com/ekiefl/pooltool@<full sha>` with the versions pinned in
`oracle/requirements.lock.txt`, downloads the upstream `tests/` directory at the pinned
commit into `oracle/.upstream/` (`ORACLE_UPSTREAM_TESTS=<path>` skips the download) and runs
`verify_env.py`, which fails if pooltool is not at the pinned commit.

## Running

Windows (use `oracle/run.sh` with the same arguments on Linux and macOS):

```powershell
.\oracle\run.ps1 oracle\gen_all.py                       # regenerate fixtures/ (about 30 s plus numba compilation on the first run)
.\oracle\run.ps1 oracle\gen_all.py --only ptmath rules   # a subset
.\oracle\run.ps1 oracle\gen_all.py --out C:\somewhere    # write elsewhere
.\oracle\run.ps1 oracle\check.py                         # determinism and equality with the committed fixtures
.\oracle\run.ps1 oracle\verify_stepwise.py fixtures      # replay the stepwise data with pooltool itself
```

`--only` takes the keys of `GENERATORS` in `oracle/gen_all.py`. At the time of writing:
`ptmath`, `physics`, `detect`, `resolve`, `objects`, `simulation`, `rules`, `playback`,
`layouts`, `serialization`, `gui_layout`, `upstream_tests`, `c01`, `c02`, `c05`, `c06`,
`c07`, `c08`, `c11`, `c14`, `c15`, `c16`, `c21`, `c26`, `c28`, `g01`, `g02`, `g04`, `g05`, `g06`,
`g09`, `g10`, `g11`, `g13`, `g17`, `o03` (mode traces) and `inventory` (last: it writes `INVENTORY.md` and
copies `oracle/fixtures_readme.md` to `fixtures/README.md`). A generator is a module
`gen_*.py` with `generate(out: Path)`; everything random is seeded, so the output does not
depend on the order or on the other generators.

## Checking determinism and consistency

`check.py` starts two separate generator processes, writes to `oracle/out/check_1` and
`check_2` (git-ignored), compares them byte for byte, and then compares run 1 with
`fixtures/`. Exit code 0 means identical. Options: `--no-committed` (skip the comparison
with `fixtures/`), `--only <names>`, and `--approx` (relative tolerance 1e-12, `--rtol`,
`--atol`) for another OS or another numpy/numba build, where libm may differ in the last
bits. The committed data is the Windows 11 x86-64 result (no AVX-512), recorded in
`fixtures/meta.json`. **Regenerate fixtures only on such a machine** (CONTRACT.md 5.7).

## What the fixtures contain

| Directory | Content | Used by |
|---|---|---|
| `unit/ptmath`, `unit/physics`, `unit/detect`, `unit/resolve`, `unit/objects`, `unit/events`, `unit/ai`, `unit/registry` | one call of a kernel with recorded inputs and outputs (or the Python exception class) | unit tests of C01 to C26 |
| `simulation/**` | 194 full shots with every event, the state of every ball after every event, and for each event the next event a fresh detector finds (`fresh_next`): 12 321 stepwise checks | C22, C28 (stepwise and full-shot parity) |
| `c28/chaos.json` | which shots change their event sequence under a one-ulp perturbation | C28 |
| `rules/**`, `layouts/**`, `rng/**`, `serialization/**`, `playback/**` | game sequences, seeded racks, random streams, file bytes, interpolated playback | C11, C23 to C26, C03, C13 |
| `upstream_tests/**` | the non-Python files of upstream's `tests/`, byte for byte | the ported pytest files |
| `gui/**` | layouts of menus and HUD, scene dumps, mode traces, the screenshot list (the PNGs go to `target/oracle-screens/`, not versioned) | the `G*` packages and the look-parity tool |
| `meta.json` | the environment that produced the data | humans |

Tolerances are not in the fixtures: a test names a class (`Exact`, `Unit`, `Iter`, `Step`,
`Shot`, `GuiF32`, `Image`) and `pooltool::testkit::tol` supplies the number
([`CONTRACT.md`](../CONTRACT.md) 5.6). `pooltool::testkit::fixtures` reads the data;
`$POOLTOOL_RUST_FIXTURES` overrides the directory.

## Adding or changing reference data

1. Add or change a `gen_*.py` and register it in `GENERATORS` of `gen_all.py`.
2. `run.ps1 oracle\gen_all.py`, then `run.ps1 oracle\check.py`.
3. Update `oracle/fixtures_readme.md` if a format changed (`fixtures/README.md` is generated
   from it).
4. Commit generator and fixtures together.

A missing fixture is a failing test, never a skipped one (`port/packages.md` F.0 rule 4).

## Moving the upstream pin

Follow [`UPSTREAM.md`](../UPSTREAM.md): list the upstream changes, port them, change
`UPSTREAM_SHA` in `oracle_env.py`, `setup.ps1`, `setup.sh` and `fetch_upstream.py`, run
`setup.* --unlocked`, regenerate everything on a reference machine and review the diff of
`fixtures/`.

## Cross-platform status

The oracle was developed and run on Windows 11 only. `setup.sh` and `run.sh` follow the
same steps but their first real test is a Linux or macOS machine; use `check.py --approx`
there.
