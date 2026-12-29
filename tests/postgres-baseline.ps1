param(
  [Parameter(Mandatory)][string] $PgBin,
  [Parameter(Mandatory)][string] $AxCli,
  [string] $Scratch = [IO.Path]::GetTempPath(),
  [switch] $Cms,
  [switch] $Recovery,
  [switch] $Migration,
  [switch] $MigrationRecovery,
  [string] $BuildTarget = '',
  [ValidateRange(1024, 65535)][int] $HttpPort = 3997,
  [ValidateRange(1024, 65535)][int] $Port = 55478
)

$ErrorActionPreference = 'Stop'
if (($Recovery -or $Migration -or $MigrationRecovery) -and !$Cms) { throw 'Recovery and migration options require -Cms' }
$repo = Split-Path $PSScriptRoot
$migrations = Join-Path $repo 'db/postgres-migrations'
$scratchRoot = Join-Path (Resolve-Path -LiteralPath $Scratch) ('legura-postgres-baseline-' + [guid]::NewGuid().ToString('N'))
$cluster = Join-Path $scratchRoot 'pg'
$log = Join-Path $scratchRoot 'postgres.log'
$password = [guid]::NewGuid().ToString('N')
$suffix = if ($IsWindows) { '.exe' } else { '' }
$initdb = Join-Path $PgBin "initdb$suffix"
$pgCtl = Join-Path $PgBin "pg_ctl$suffix"
$psql = Join-Path $PgBin "psql$suffix"
$serverOptions = "-h 127.0.0.1 -p $Port"
if (!$IsWindows) { $serverOptions += ' -c unix_socket_directories=' }
$pg = @('-X', '-h', '127.0.0.1', '-p', "$Port", '-U', 'legura_test', '-d', 'postgres', '-v', 'ON_ERROR_STOP=1')
$server = $false

function Invoke-Tool([string] $Exe, [string[]] $Arguments) {
  & $Exe @Arguments
  if ($LASTEXITCODE -ne 0) { throw "$(Split-Path -Leaf $Exe) failed ($LASTEXITCODE)" }
}

[IO.Directory]::CreateDirectory($scratchRoot) | Out-Null
Write-Host "Local test artifacts: $scratchRoot"
try {
  foreach ($variable in @(Get-ChildItem Env: | Where-Object Name -Match '^PG')) {
    Remove-Item -LiteralPath "Env:$($variable.Name)"
  }
  $passFile = Join-Path $scratchRoot 'init-password.tmp'
  try {
    [IO.File]::WriteAllText($passFile, $password)
    Invoke-Tool $initdb @('-D', $cluster, '-U', 'legura_test', '--auth=scram-sha-256', '--encoding=UTF8', '--locale=C', "--pwfile=$passFile")
  } finally { if (Test-Path -LiteralPath $passFile) { Remove-Item -LiteralPath $passFile } }
  Invoke-Tool $pgCtl @('start', '-D', $cluster, '-l', $log, '-o', $serverOptions, '-w')
  $server = $true
  $env:PGPASSWORD = $password
  Invoke-Tool $psql ($pg + @('-c', 'CREATE SCHEMA legura; ALTER ROLE legura_test SET search_path = legura;'))

  [IO.File]::WriteAllText((Join-Path $scratchRoot 'Axonyx.toml'), "[app]`nname = `"legura-baseline-test`"`n")
  Push-Location $scratchRoot
  try {
    foreach ($name in @(Get-ChildItem Env: | Where-Object Name -Match '^(AX_SECRET_|AX_PUBLIC_|DB_|DATABASE_)' | Select-Object -ExpandProperty Name)) {
      Remove-Item -LiteralPath "Env:$name"
    }
    $env:AX_SECRET_DB_DIALECT = 'postgres'
    $env:AX_SECRET_DB_TRANSPORT = 'direct'
    $env:AX_SECRET_DB_URL = "postgresql://legura_test:${password}@127.0.0.1:${Port}/postgres?sslmode=disable"
    Invoke-Tool $AxCli @('db', 'migrate', '--dir', $migrations)
    Invoke-Tool $AxCli @('db', 'migrate', '--dir', $migrations)
    Invoke-Tool $psql ($pg + @('-f', (Join-Path $PSScriptRoot 'postgres-baseline.sql')))
    Invoke-Tool $AxCli @('db', 'rollback', '--dir', $migrations)
    $count = Invoke-Tool $psql ($pg + @('-Atc', "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'legura' AND table_name <> '_axonyx_migrations';"))
    if ($count -ne '0') { throw 'Rollback left product tables or views behind' }
    Invoke-Tool $AxCli @('db', 'migrate', '--dir', $migrations)
    Write-Host 'PASS: PostgreSQL baseline, guards, starters, rollback and reapply'
    if ($Cms) {
      & (Join-Path $PSScriptRoot 'postgres-cms.ps1') -AxCli $AxCli -Artifacts $scratchRoot `
        -Port $HttpPort -BuildTarget $BuildTarget -PgBin $PgBin -Recovery:$Recovery `
        -Migration:($Migration -or $MigrationRecovery) -MigrationRecovery:$MigrationRecovery
    }
  } finally { Pop-Location }
} finally {
  if ($server) { Invoke-Tool $pgCtl @('stop', '-D', $cluster, '-m', 'fast', '-w') }
}
