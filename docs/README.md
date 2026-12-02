# Documentation

| Page | What it answers |
|---|---|
| [architecture.md](architecture.md) | How the workspace is laid out, how Python modules map to Rust modules, what the rules of "1:1" mean in code |
| [oracle.md](oracle.md) | How to run the Python reference harness, what it produces, how the fixtures are checked |
| [parity-status.md](parity-status.md) | What is ported and verified against the oracle, per package, and what is still open |
| [settings.md](settings.md) | Where the port keeps its files, every setting, and the carom table deviation (D1) |
| [building.md](building.md) | Building, testing, running, packaging and releasing on Windows, Linux and macOS |

The binding documents are in the repository root and `port/`:
[`CONTRACT.md`](../CONTRACT.md) (rules, formats, tolerances, deviations),
[`CLAUDE.md`](../CLAUDE.md) (working rules), [`UPSTREAM.md`](../UPSTREAM.md)
(the pinned pooltool version), and the appendices
[`port/modules.md`](../port/modules.md), [`port/packages.md`](../port/packages.md),
[`port/settings.md`](../port/settings.md), [`port/gui.md`](../port/gui.md).
The documents in `docs/` explain; where they disagree with the contract, the
contract wins and the page is wrong.
