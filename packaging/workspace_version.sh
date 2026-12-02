#!/usr/bin/env bash
# Prints [workspace.package] version of the root Cargo.toml.
set -euo pipefail
cd "$(dirname "$0")/.."
awk '/^\[workspace.package\]/{f=1;next} /^\[/{f=0} f && /^version *=/{gsub(/[" ]/,"",$0); sub(/version=/,"",$0); print; exit}' Cargo.toml
