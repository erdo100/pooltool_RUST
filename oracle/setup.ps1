# Create oracle/.venv with pooltool at the pinned upstream commit (Windows).
#
#   .\oracle\setup.ps1                 install from requirements.lock.txt
#   .\oracle\setup.ps1 -Unlocked       resolve afresh and rewrite the lock
#   .\oracle\setup.ps1 -Python "C:\Python312\python.exe"
#
# Python 3.10 to 3.13 is required (pooltool 0.6.0: requires-python >=3.10,<3.14).
# Nothing here imports pooltool; the first import happens through run.ps1, which
# redirects the home directory to oracle/.home first.

param(
    [string]$Python = "",
    [switch]$Unlocked
)

# Not "Stop": Windows PowerShell 5.1 turns any stderr line of a native
# program into a terminating error when output is redirected. Failures are
# detected through $LASTEXITCODE instead.
$ErrorActionPreference = "Continue"

$Here = $PSScriptRoot
$Sha = "05297116b4972486ee3faa72eecb47891231554f"
$Venv = Join-Path $Here ".venv"
$Lock = Join-Path $Here "requirements.lock.txt"
$Panda3dIndex = "https://archive.panda3d.org/simple/"
$Package = "pooltool-billiards @ git+https://github.com/ekiefl/pooltool@$Sha"

function Find-Python {
    if ($Python) { return ,@($Python) }
    foreach ($v in @("3.13", "3.12", "3.11", "3.10")) {
        try {
            & py "-$v" -c "import sys" 2>$null
            if ($LASTEXITCODE -eq 0) { return ,@("py", "-$v") }
        } catch {}
    }
    throw "No Python 3.10 to 3.13 found. Pass -Python <path to python.exe>."
}

$Py = Find-Python
$PyExe = $Py[0]
$PyArgs = @()
if ($Py.Length -gt 1) { $PyArgs = $Py[1..($Py.Length - 1)] }

& $PyExe @PyArgs -c "import sys; assert (3, 10) <= sys.version_info[:2] <= (3, 13), sys.version"
if ($LASTEXITCODE -ne 0) { throw "Python must be 3.10 to 3.13." }

if (-not (Test-Path $Venv)) {
    Write-Host "Creating $Venv"
    & $PyExe @PyArgs -m venv $Venv
    if ($LASTEXITCODE -ne 0) { throw "venv creation failed" }
}

$VPy = Join-Path $Venv "Scripts\python.exe"
& $VPy -m pip install --disable-pip-version-check --upgrade pip
if ($LASTEXITCODE -ne 0) { throw "pip upgrade failed" }

if ((Test-Path $Lock) -and -not $Unlocked) {
    Write-Host "Installing from $Lock"
    & $VPy -m pip install --disable-pip-version-check --extra-index-url $Panda3dIndex -r $Lock
    if ($LASTEXITCODE -ne 0) { throw "pip install from the lock failed" }
} else {
    Write-Host "Resolving $Package"
    & $VPy -m pip install --disable-pip-version-check --extra-index-url $Panda3dIndex $Package
    if ($LASTEXITCODE -ne 0) { throw "pip install failed" }
    & $VPy (Join-Path $Here "make_lock.py") $Lock
    if ($LASTEXITCODE -ne 0) { throw "writing the lock failed" }
    Write-Host "Wrote $Lock"
}

# The upstream tests/ directory (data files for fixtures/upstream_tests/ and the quartic test sets)
& $VPy (Join-Path $Here "fetch_upstream.py")
if ($LASTEXITCODE -ne 0) { throw "fetching the upstream tests failed" }

# Check the isolation and the installed versions (imports pooltool once, which
# also compiles the numba functions into the cache).
& (Join-Path $Here "run.ps1") (Join-Path $Here "verify_env.py")
if ($LASTEXITCODE -ne 0) { throw "environment check failed" }
