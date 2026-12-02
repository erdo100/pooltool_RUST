# Run a Python script of the oracle with the isolated home (Windows).
#
#   .\oracle\run.ps1 oracle\gen_all.py
#   .\oracle\run.ps1 oracle\check.py
#
# pooltool writes its settings to Path.home()/.config/pooltool at import time
# (pooltool/config/paths.py). This runner points the home directory, and every
# other per-user directory a library might write to, at oracle/.home before
# Python starts, and pins all thread pools to one thread. The changes are made
# for the child process only and undone afterwards, so the calling shell keeps
# its own environment. oracle/oracle_env.py checks the redirect again inside
# Python before pooltool is imported.

# No param() block on purpose: with one, PowerShell would try to bind arguments
# such as --out or -v of the Python script to its own common parameters.
if ($args.Count -lt 1) { throw "usage: run.ps1 <script.py> [args...]" }
$Script = [string]$args[0]
$Rest = @()
if ($args.Count -gt 1) { $Rest = @($args[1..($args.Count - 1)]) }

# Not "Stop": Windows PowerShell 5.1 turns any stderr line of a native
# program into a terminating error when output is redirected. Failures are
# detected through $LASTEXITCODE instead.
$ErrorActionPreference = "Continue"

$Here = $PSScriptRoot
$OracleHome = Join-Path $Here ".home"
$VPy = Join-Path $Here ".venv\Scripts\python.exe"
if (-not (Test-Path $VPy)) { throw "$VPy not found. Run oracle\setup.ps1 first." }

New-Item -ItemType Directory -Force $OracleHome | Out-Null
$OracleHome = (Resolve-Path $OracleHome).Path

$Vars = [ordered]@{
    USERPROFILE           = $OracleHome
    HOME                  = $OracleHome
    HOMEDRIVE             = $null
    HOMEPATH              = $null
    APPDATA               = (Join-Path $OracleHome "AppData\Roaming")
    LOCALAPPDATA          = (Join-Path $OracleHome "AppData\Local")
    XDG_CONFIG_HOME       = (Join-Path $OracleHome ".config")
    XDG_CACHE_HOME        = (Join-Path $OracleHome ".cache")
    XDG_DATA_HOME         = (Join-Path $OracleHome ".local\share")
    NUMBA_CACHE_DIR       = (Join-Path $OracleHome ".numba_cache")
    ORACLE_HOME           = $OracleHome
    OPENBLAS_NUM_THREADS  = "1"
    OMP_NUM_THREADS       = "1"
    MKL_NUM_THREADS       = "1"
    NUMBA_NUM_THREADS     = "1"
    VECLIB_MAXIMUM_THREADS = "1"
    PYTHONHASHSEED        = "0"
    PYTHONUTF8            = "1"
    PYTHONNOUSERSITE      = "1"
}

$Saved = @{}
foreach ($k in $Vars.Keys) {
    $Saved[$k] = [Environment]::GetEnvironmentVariable($k, "Process")
}

try {
    foreach ($k in $Vars.Keys) {
        [Environment]::SetEnvironmentVariable($k, $Vars[$k], "Process")
    }
    & $VPy $Script @Rest
    $Code = $LASTEXITCODE
} finally {
    foreach ($k in $Saved.Keys) {
        [Environment]::SetEnvironmentVariable($k, $Saved[$k], "Process")
    }
}
exit $Code
