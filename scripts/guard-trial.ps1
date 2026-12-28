# A shipped version adds games by itself (policy=all). CI runs it for real, so it must never have a
# connected account. RAZZIA_TRIAL, read at compile time, restricts a trial build to a single offer;
# outside this file, policy.rs and the documentation, that name is banned from the repository.
#
#   -Sources              no trial variable, no secret read by a workflow, no private signing key
#   -Variable [-Trial]    the variable is defined only if a trial is requested
#   -Log <file>           the program that wrote this log is the shipped version
#   -Database <file>      the engine that wrote this database saw no account and attempted nothing
#   -Proofs               each check above fails when it must (CI only)
param([switch]$Sources, [switch]$Variable, [switch]$Trial, [string]$Log, [string]$Database, [switch]$Proofs, [string]$Repo = "$PSScriptRoot/..")
$ErrorActionPreference = 'Stop'

if ($Sources) {
  $found = @(git -C $Repo grep -I -i -l 'RAZZIA_TRIAL' -- ':!scripts/guard-trial.ps1' ':!crates/contracts/src/policy.rs' ':!docs/' ':!*.md')
  if ($LASTEXITCODE -gt 1) { throw 'cannot search the repository' }
  if ($found) { throw "trial variable named in: $($found -join ', ')" }
  # A store account could only reach CI this way.
  $found = @(git -C $Repo grep -I -i -l -E 'secrets *(\.|\[)|secrets: *inherit' -- '.github/')
  if ($LASTEXITCODE -gt 1) { throw 'cannot search the workflows' }
  if ($found) { throw "secret read by: $($found -join ', ')" }
  # Private signing key, in tracked files or anywhere in the history. The pattern is cut in two so that
  # it does not find itself.
  $pattern = 'dW50cnVzdGVkIGNvbW1lbnQ6IHJzaWdu' + 'IGVuY3J5cHRlZCBzZWNyZXQga2V5'
  $found = @(git -C $Repo grep -I -l $pattern) + @(git -C $Repo log --all --format=%h "-S$pattern")
  if ($found) { throw "private signing key in the repository: $($found -join ', ')" }
  Write-Output 'ok: no file names the trial variable, no workflow reads a secret, no private key'
}

if ($Variable) {
  $defined = Test-Path Env:RAZZIA_TRIAL
  if ($defined -and -not $Trial) { throw 'RAZZIA_TRIAL is defined: this build could make a real click. Remove it, or ask for the trial with -Trial.' }
  if ($Trial -and -not $defined) { throw '-Trial requires RAZZIA_TRIAL=<store>:<reference>.' }
}

if ($Log) {
  $lines = @(Select-String -LiteralPath $Log -Pattern 'policy=' -Encoding utf8 | ForEach-Object Line)
  if (-not $lines) { throw 'the program does not announce its click policy' }
  # Exact wording, to the end of the line, at every start.
  $others = @($lines | Where-Object { $_ -cnotmatch ' INFO razzia_core::engine: final click policy=all$' })
  if ($others) { throw "unexpected click policy: $($others[0])" }
  Write-Output "ok: policy=all, announced $($lines.Count) times"
}

if ($Database) {
  # The engine only opens an attempt with a connected account, and always before clicking.
  $read = @'
const { DatabaseSync } = require("node:sqlite");
const db = new DatabaseSync(process.argv[1], { readOnly: true });
const n = sql => db.prepare(sql).get().n;
console.log([n("SELECT count(*) n FROM offer"),
  n("SELECT count(*) n FROM account WHERE state NOT IN ('disconnected', 'unknown')"),
  n("SELECT count(*) n FROM attempt")].join(" "));
'@
  $result = node --no-warnings -e $read $Database
  if ($LASTEXITCODE -or $result -notmatch '^\d+ \d+ \d+$') { throw 'unreadable database' }
  $offers, $accounts, $attempts = $result -split ' '
  if ($accounts -ne '0') { throw "connected account: $accounts" }
  if ($attempts -ne '0') { throw "claim attempted: $attempts" }
  Write-Output "ok: $offers offers seen, no connected account, no claim attempted"
}

if ($Proofs) {
  if (-not $env:GITHUB_ACTIONS) { throw 'Starts a program: in CI only.' }
  function Test-Refusal([string]$What, [string]$Expected, [scriptblock]$Action) {
    $failure = $null
    try { $null = & $Action } catch { $failure = "$_" }
    if ($null -eq $failure) { throw "PROOF FAILED, wrongly accepted: $What" }
    if ($failure -notlike "*$Expected*") { throw "PROOF FAILED, refused for another reason: ${What}: $failure" }
    Write-Output "ok, refused: $What"
  }
  $guard = $PSCommandPath
  $tmp = New-Item (Join-Path ([IO.Path]::GetTempPath()) "razzia-guard-$PID") -ItemType Directory
  try {
    # 1. Sources, in a disposable repository.
    $sample = New-Item "$tmp/repo" -ItemType Directory
    git -C $sample init -q
    New-Item "$sample/docs" -ItemType Directory | Out-Null
    Set-Content "$sample/docs/note.md" 'RAZZIA_TRIAL'
    git -C $sample add -A
    & $guard -Sources -Repo $sample
    foreach ($file in '.cargo/config.toml', 'scripts/build.ps1', 'scripts/package.json', '.github/workflows/ci.yml', 'src-tauri/build.rs') {
      New-Item "$sample/$file" -ItemType File -Force -Value 'razzia_trial = "steam:1"' | Out-Null
      git -C $sample add -A
      Test-Refusal "variable named in $file" $file { & $guard -Sources -Repo $sample }
      git -C $sample rm -q -f $file
    }

    New-Item "$sample/.github/workflows/ci.yml" -ItemType File -Force -Value 'account: ${{ secrets.ACCOUNT }}' | Out-Null
    git -C $sample add -A
    Test-Refusal 'workflow that reads a secret' 'secret read' { & $guard -Sources -Repo $sample }

    git -C $sample rm -q -f .github/workflows/ci.yml

    # Disposable key, without a password, forgotten then removed: the history keeps it.
    node "$PSScriptRoot/node_modules/@tauri-apps/cli/tauri.js" signer generate --ci -w "$sample/docs/note.txt" *> $null
    git -C $sample add -A
    Test-Refusal 'tracked private key' 'private signing key' { & $guard -Sources -Repo $sample }
    git -C $sample -c user.name=x -c user.email=x@example.test commit -q -m test
    git -C $sample rm -q -f docs/note.txt
    git -C $sample -c user.name=x -c user.email=x@example.test commit -q -m removal
    Test-Refusal 'private key in the history' 'private signing key' { & $guard -Sources -Repo $sample }

    # 2. Installer build.
    Test-Refusal '-Trial without the variable' '-Trial requires' { & "$PSScriptRoot/build-installer.ps1" -Trial }
    $env:RAZZIA_TRIAL = 'steam:1'
    Test-Refusal 'installer built with the variable, without -Trial' 'real click' { & "$PSScriptRoot/build-installer.ps1" }
    & $guard -Variable -Trial

    # 3. Made-up logs.
    $prefix = '2026-12-27T21:06:33.876300Z  INFO razzia_core::engine: final click policy='
    foreach ($case in @(
        @('log without announcement', 'does not announce', @('2026-12-27T21:06:33.876300Z  INFO razzia: started version="0.1.0"')),
        @('policy=none', 'unexpected', @("${prefix}none")),
        @('policy=only', 'unexpected', @("${prefix}only steam:1")),
        @('similar wording', 'unexpected', @("${prefix}nones")),
        @('one bad start out of two', 'unexpected', @("${prefix}all", "${prefix}none")))) {
      Set-Content "$tmp/log" $case[2] -Encoding utf8
      Test-Refusal $case[0] $case[1] { & $guard -Log "$tmp/log" }
    }
    Set-Content "$tmp/log" "${prefix}all" -Encoding utf8
    & $guard -Log "$tmp/log"

    # 4. Made-up databases, with only the columns that are read.
    $create = @'
const { DatabaseSync } = require("node:sqlite");
new DatabaseSync(process.argv[1]).exec("CREATE TABLE offer (x); CREATE TABLE account (state); CREATE TABLE attempt (x);" + process.argv[2]);
'@
    foreach ($case in @(
        @('connected account', 'connected account', "INSERT INTO account VALUES ('connected')"),
        @('expired session', 'connected account', "INSERT INTO account VALUES ('expired')"),
        @('claim attempted', 'claim attempted', 'INSERT INTO attempt VALUES (1)'))) {
      Remove-Item "$tmp/sample.db" -ErrorAction SilentlyContinue
      node --no-warnings -e $create "$tmp/sample.db" $case[2]
      Test-Refusal $case[0] $case[1] { & $guard -Database "$tmp/sample.db" }
    }
    Remove-Item "$tmp/sample.db"
    node --no-warnings -e $create "$tmp/sample.db" "INSERT INTO account VALUES ('disconnected')"
    & $guard -Database "$tmp/sample.db"

    # 5. A real trial program. Development build, never published; stopped before the first check, which
    # starts after 30 s, and `steam:1` does not exist.
    cargo build -p razzia --locked --manifest-path "$PSScriptRoot/../Cargo.toml"
    if ($LASTEXITCODE) { throw 'the trial build failed' }
    Remove-Item Env:RAZZIA_TRIAL
    $env:RAZZIA_DATA_DIR = "$tmp/data"
    $app = Start-Process "$PSScriptRoot/../target/debug/razzia.exe" '--hidden' -PassThru
    $appLog = "$tmp/data/logs/razzia.log"
    for ($i = 0; $i -lt 100 -and -not ((Test-Path $appLog) -and (Select-String $appLog -Pattern 'policy=' -Quiet)); $i++) { Start-Sleep -Milliseconds 100 }
    Stop-Process -Id $app.Id
    $app.WaitForExit()
    Test-Refusal 'real program compiled with the variable' 'only steam:1' { & $guard -Log $appLog }
  }
  finally {
    Remove-Item Env:RAZZIA_TRIAL, Env:RAZZIA_DATA_DIR -ErrorAction SilentlyContinue
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
  }
  Write-Output 'Each check fails when it must.'
}
