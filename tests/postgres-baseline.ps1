param(
  [Parameter(Mandatory)][string] $PgBin,
  [Parameter(Mandatory)][string] $AxCli,
  [string] $Scratch = [IO.Path]::GetTempPath(),
  [switch] $Cms,
  [switch] $Recovery,
  [switch] $Migration,
  [switch] $MigrationRecovery,
  [string] $TlsOpenSsl = '',
  [string] $BuildTarget = '',
  [ValidateRange(1024, 65535)][int] $HttpPort = 3997,
  [ValidateRange(1024, 65535)][int] $Port = 55478
)

$ErrorActionPreference = 'Stop'
if (($Recovery -or $Migration -or $MigrationRecovery) -and !$Cms) { throw 'Recovery and migration options require -Cms' }
if ($TlsOpenSsl -and (!$Cms -or $Recovery -or $Migration -or $MigrationRecovery)) { throw 'Use -TlsOpenSsl with -Cms and no offline maintenance options' }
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
  $dbAuthority = "127.0.0.1:${Port}"
  $driverOptions = 'sslmode=disable'
  $wrongCa = ''
  if ($TlsOpenSsl) {
    $ca = Join-Path $scratchRoot 'ca.crt'
    $wrongCa = Join-Path $scratchRoot 'other-ca.crt'
    $caKey = Join-Path $scratchRoot 'ca.key'
    $serverKey = Join-Path $cluster 'server.key'
    $request = Join-Path $scratchRoot 'server.csr'
    $requestConfig = Join-Path $scratchRoot 'openssl-req.cnf'
    $extensions = Join-Path $scratchRoot 'server-ext.cnf'
    [IO.File]::WriteAllText($requestConfig, "[req]`ndistinguished_name=dn`n[dn]`n")
    [IO.File]::WriteAllText($extensions, "subjectAltName=DNS:localhost`nextendedKeyUsage=serverAuth`nbasicConstraints=CA:FALSE`n")
    $req = @('req', '-config', $requestConfig, '-newkey', 'rsa:2048', '-nodes')
    Invoke-Tool $TlsOpenSsl ($req + @('-x509', '-days', '2', '-subj', '/CN=Legura Test CA', '-addext', 'basicConstraints=critical,CA:TRUE', '-keyout', $caKey, '-out', $ca))
    Invoke-Tool $TlsOpenSsl ($req + @('-x509', '-days', '2', '-subj', '/CN=Unrelated Test CA', '-addext', 'basicConstraints=critical,CA:TRUE', '-keyout', (Join-Path $scratchRoot 'other-ca.key'), '-out', $wrongCa))
    Invoke-Tool $TlsOpenSsl ($req + @('-new', '-subj', '/CN=localhost', '-keyout', $serverKey, '-out', $request))
    Invoke-Tool $TlsOpenSsl @('x509', '-req', '-in', $request, '-CA', $ca, '-CAkey', $caKey, '-CAcreateserial', '-days', '2', '-extfile', $extensions, '-out', (Join-Path $cluster 'server.crt'))
    if (!$IsWindows) { Invoke-Tool 'chmod' @('600', $serverKey) }
    [IO.File]::WriteAllText((Join-Path $cluster 'pg_hba.conf'), "hostssl all all 127.0.0.1/32 scram-sha-256`nhostnossl all all 127.0.0.1/32 reject`n")
    $serverOptions += ' -c ssl=on -c log_connections=on'
    $pg[2] = 'localhost'
    $env:PGSSLMODE = 'verify-full'
    $env:PGSSLROOTCERT = $ca
    $dbAuthority = "localhost:${Port}"
    $driverOptions = 'sslmode=verify-full&sslrootcert=' + [uri]::EscapeDataString($ca.Replace('\', '/'))
  }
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
    $env:AX_SECRET_DB_URL = "postgresql://legura_test:${password}@${dbAuthority}/postgres?$driverOptions"
    if ($TlsOpenSsl) {
      $baseline = Join-Path $migrations '20261214000000_001_baseline/up.sql'
      Invoke-Tool $psql ($pg + @('--single-transaction', '-f', $baseline))
      & (Join-Path $PSScriptRoot 'postgres-cms.ps1') -AxCli $AxCli -Artifacts $scratchRoot `
        -Port $HttpPort -BuildTarget $BuildTarget -PgBin $PgBin -WrongTlsCa $wrongCa
      return
    }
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
