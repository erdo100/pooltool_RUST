# Upstream pin

The port follows exactly one upstream version of pooltool:

| | |
|---|---|
| Repository | https://github.com/ekiefl/pooltool |
| Commit | `05297116` (2026-11-30, "perf: reduce collision-cache invalidation overhead without changing behavior (#403)") |
| Package version | `pooltool-billiards` 0.6.0 |

Every Rust module is a translation of the Python module of the same name at
this commit. The oracle (`oracle/`) installs pooltool at this commit and
produces the reference data the Rust tests compare against.

Moving the pin to a newer commit is a deliberate step: list the upstream
changes since the pin, port them, regenerate the reference data with the
oracle, and change this file in the same commit.
