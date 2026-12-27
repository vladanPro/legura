# Run in a dedicated PowerShell process; all database and HTTP traffic is loopback-only.
param(
  [Parameter(Mandatory)][string] $PgBin,
  [Parameter(Mandatory)][string] $AxCli,
  [Parameter(Mandatory)][string] $Scaffold,
  [string] $Scratch = [IO.Path]::GetTempPath(),
  [int] $PgPort = 55474,
  [int] $HttpPort = 3994
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot
$scratchRoot = Join-Path (Resolve-Path -LiteralPath $Scratch) ('legura-pg-pilot-' + [guid]::NewGuid().ToString('N'))
$cluster = Join-Path $scratchRoot 'pg'
$pgLog = Join-Path $scratchRoot 'postgres.log'
$base = "http://127.0.0.1:$HttpPort"
$basePg = @('-X', '-h', '127.0.0.1', '-p', "$PgPort", '-v', 'ON_ERROR_STOP=1')
$password = [guid]::NewGuid().ToString('N')
$setupToken = [guid]::NewGuid().ToString('N')
$utf8 = [Text.UTF8Encoding]::new($false)
$server = $null
$dbRunning = $false
$handlers = [Net.Http.HttpClientHandler]::new()
$handlers.AllowAutoRedirect = $false
$handlers.UseCookies = $false
$handlers.UseProxy = $false
$client = [Net.Http.HttpClient]::new($handlers)
$client.Timeout = [TimeSpan]::FromSeconds(5)

function Run([string] $Exe, [string[]] $Arguments) {
  & $Exe @Arguments
  if ($LASTEXITCODE -ne 0) { throw "$(Split-Path -Leaf $Exe) exited $LASTEXITCODE" }
}

function Write-Fixture([string] $File, [string] $Contents) {
  $target = Join-Path $script:app $File
  [IO.Directory]::CreateDirectory((Split-Path $target)) | Out-Null
  [IO.File]::WriteAllText($target, $Contents, $utf8)
}

function Request([string] $Path, [int] $Status = 200, [hashtable] $Fields, [string] $Cookie = '', [string] $Token = '') {
  $method = if ($null -eq $Fields) { [Net.Http.HttpMethod]::Get } else { [Net.Http.HttpMethod]::Post }
  $req = [Net.Http.HttpRequestMessage]::new($method, "$base$Path")
  try {
    $req.Headers.Add('Origin', $base)
    $req.Headers.Add('Accept', 'text/html')
    if ($Cookie) { $req.Headers.Add('Cookie', $Cookie) }
    if ($Token) { $req.Headers.Add('X-Axonyx-CSRF', $Token) }
    if ($Fields) {
      $encoded = ($Fields.GetEnumerator() | ForEach-Object { "$($_.Key)=$([uri]::EscapeDataString([string]$_.Value))" }) -join '&'
      $req.Content = [Net.Http.StringContent]::new($encoded, $utf8, 'application/x-www-form-urlencoded')
    }
    $response = $client.SendAsync($req).GetAwaiter().GetResult()
    try {
      $actual = [int]$response.StatusCode
      if ($actual -ne $Status) { throw "Expected HTTP $Status for $Path, got $actual" }
      $cookies = @()
      if ($response.Headers.Contains('Set-Cookie')) { $cookies = @($response.Headers.GetValues('Set-Cookie') | ForEach-Object { $_.Split(';')[0] }) }
      return @{ Body = $response.Content.ReadAsStringAsync().GetAwaiter().GetResult(); Cookies = $cookies; Location = [string]$response.Headers.Location }
    } finally { $response.Dispose() }
  } finally { $req.Dispose() }
}

function Start-App {
  $options = @{
    FilePath = (Join-Path $env:CARGO_TARGET_DIR 'release/axonyx-production.exe')
    WorkingDirectory = $script:app; PassThru = $true
    RedirectStandardOutput = (Join-Path $scratchRoot 'server.out'); RedirectStandardError = (Join-Path $scratchRoot 'server.err')
  }
  if ($IsWindows) { $options.WindowStyle = 'Hidden' }
  $script:server = Start-Process @options
  for ($i = 0; $i -lt 60; $i++) {
    if ($script:server.HasExited) { throw "Pilot server failed; see $scratchRoot/server.err" }
    try { if ((Request '/').Body -match 'Local Legura Postgres pilot') { return } } catch { }
    Start-Sleep -Milliseconds 250
  }
  throw "Pilot server did not become ready; see $scratchRoot/server.err"
}

function Stop-App {
  if ($script:server -and !$script:server.HasExited) { Stop-Process -Id $script:server.Id; $script:server.WaitForExit() }
}

function Assert-PublicPages {
  $listing = (Request '/pages').Body
  if ($listing -notmatch 'Published pilot page' -or $listing -match 'Private pilot draft') { throw 'Anonymous listing did not filter drafts' }
  if ((Request '/pages/published').Body -notmatch 'Published body') { throw 'Published detail missing' }
  if ((Request '/pages/private' 404).Body -match 'Private body|Private pilot draft') { throw 'Draft leaked in 404' }
}

[IO.Directory]::CreateDirectory($scratchRoot) | Out-Null
Write-Host "Pilot artifacts: $scratchRoot"
$serverOptions = "-h 127.0.0.1 -p $PgPort"
try {
  foreach ($name in @(Get-ChildItem Env: | Where-Object Name -Match '^(AX_SECRET_|AX_PUBLIC_|PG|DB_|DATABASE_|DATA_|SESSION_|SETUP_TOKEN$)' | Select-Object -ExpandProperty Name)) {
    Remove-Item -LiteralPath "Env:$name"
  }
  $adminPassword = [guid]::NewGuid().ToString('N')
  $passFile = Join-Path $scratchRoot 'init-password.tmp'
  try {
    [IO.File]::WriteAllText($passFile, $adminPassword, $utf8)
    Run "$PgBin/initdb.exe" @('-D', $cluster, '-U', 'pilot_admin', '--auth=scram-sha-256', '--encoding=UTF8', '--locale=C', "--pwfile=$passFile")
  } finally { if (Test-Path -LiteralPath $passFile) { Remove-Item -LiteralPath $passFile } }
  Run "$PgBin/pg_ctl.exe" @('start', '-D', $cluster, '-l', $pgLog, '-o', $serverOptions, '-w')
  $dbRunning = $true
  $env:PGPASSWORD = $adminPassword
  $env:PILOT_DB_PASSWORD = [guid]::NewGuid().ToString('N')
  @'
\getenv pilot_password PILOT_DB_PASSWORD
CREATE ROLE legura_pilot LOGIN PASSWORD :'pilot_password';
CREATE DATABASE legura_pilot;
REVOKE ALL ON DATABASE legura_pilot FROM PUBLIC;
GRANT CONNECT ON DATABASE legura_pilot TO legura_pilot;
\connect legura_pilot
REVOKE ALL ON SCHEMA public FROM PUBLIC;
CREATE SCHEMA legura AUTHORIZATION legura_pilot;
ALTER ROLE legura_pilot IN DATABASE legura_pilot SET search_path = legura;
'@ | & "$PgBin/psql.exe" @basePg -U pilot_admin -d postgres
  if ($LASTEXITCODE -ne 0) { throw 'Could not initialize isolated test database' }
  $env:PGPASSWORD = $env:PILOT_DB_PASSWORD
  $env:AX_SECRET_DB_URL = "postgresql://legura_pilot:$($env:PILOT_DB_PASSWORD)@127.0.0.1:$PgPort/legura_pilot?sslmode=disable"
  $env:AX_SECRET_DB_DIALECT = 'postgres'
  $env:AX_SECRET_DB_TRANSPORT = 'direct'
  $env:AX_SECRET_SETUP_TOKEN = $setupToken
  $env:AX_SECRET_SESSION_KEY = [guid]::NewGuid().ToString('N') + [guid]::NewGuid().ToString('N')
  $env:AX_SECRET_SESSION_COOKIE_SECURE = 'false'
  $env:AXONYX_HOST = '127.0.0.1'
  $env:AXONYX_PORT = "$HttpPort"
  $env:CARGO_TARGET_DIR = Join-Path $scratchRoot 'target'
  $scaffoldRoot = Join-Path $scratchRoot 'scaffold'
  Run $Scaffold @($scaffoldRoot, '--template', 'minimal', '--runtime-version', '0.9.4', '--yes')
  $script:app = Join-Path $scratchRoot 'pilot'
  [IO.Directory]::CreateDirectory($script:app) | Out-Null
  foreach ($name in @('Axonyx.toml', 'Cargo.toml')) {
    Copy-Item -LiteralPath (Join-Path $scaffoldRoot $name) -Destination $script:app
  }
  Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'postgres-pilot/app') -Destination $script:app -Recurse -Force
  Write-Fixture 'app/setup/actions.ax' ([IO.File]::ReadAllText((Join-Path $repo 'app/setup/actions.ax')))
  Write-Fixture 'app/setup/loader.ax' ([IO.File]::ReadAllText((Join-Path $repo 'app/setup/loader.ax')))
  Write-Fixture 'db/migrations/20261008000000_001_identity/up.sql' @'
CREATE TABLE legura_users (id TEXT PRIMARY KEY, email TEXT NOT NULL, role TEXT NOT NULL CHECK (role = 'admin'));
CREATE UNIQUE INDEX legura_users_email ON legura_users (lower(email));
CREATE TABLE legura_credentials (user_id TEXT PRIMARY KEY REFERENCES legura_users(id), email TEXT NOT NULL, password_hash TEXT NOT NULL);
CREATE UNIQUE INDEX legura_credentials_email ON legura_credentials (lower(email));
CREATE TABLE legura_installation (id INTEGER PRIMARY KEY CHECK (id = 1), site_name TEXT NOT NULL, admin_id TEXT NOT NULL REFERENCES legura_users(id), starter TEXT NOT NULL DEFAULT 'blank' CHECK (starter IN ('blank', 'basic')));
'@
  Write-Fixture 'db/migrations/20261008000000_001_identity/down.sql' @'
DROP TABLE legura_installation;
DROP TABLE legura_credentials;
DROP TABLE legura_users;
'@
  foreach ($direction in @('up', 'down')) {
    Write-Fixture "db/migrations/20261109000000_002_pages/$direction.sql" ([IO.File]::ReadAllText((Join-Path $repo "db/migrations/20261109000000_008_pages/$direction.sql")))
  }
  Push-Location $script:app
  try {
    Run $AxCli @('db', 'migrate')
    Run $AxCli @('db', 'pull', '--schema', 'legura')
    Run $AxCli @('db', 'check')
    Run $AxCli @('check')
    Run $AxCli @('build', '--clean', '--compiled')
    Start-App
    Request '/setup' | Out-Null
    $csrf = Request '/__axonyx/csrf'
    $anonymous = $csrf.Cookies -join '; '
    $proof = ($csrf.Body | ConvertFrom-Json).token
    $installed = Request '/__axonyx/action?path=%2Fsetup&name=Install' 303 @{ siteName = 'Local Legura'; email = 'owner@example.test'; password = $password; setupToken = $setupToken; starter = 'blank' } $anonymous $proof
    if ($installed.Location -ne '/admin' -or !$installed.Cookies) { throw 'Setup did not issue an admin session' }
    Request '/setup' 403 | Out-Null
    $cookie = $installed.Cookies -join '; '
    $adminProof = ((Request '/__axonyx/csrf' -Cookie $cookie).Body | ConvertFrom-Json).token
    $create = '/__axonyx/action?path=%2Fadmin&name=CreatePilotPage'
    $page = @{ slug = 'published'; title = 'Published pilot page'; body = 'Published body' }
    Request $create 403 $page $anonymous $proof | Out-Null
    Request $create 303 $page $cookie $adminProof | Out-Null
    Request $create 303 @{ slug = 'private'; title = 'Private pilot draft'; body = 'Private body' } $cookie $adminProof | Out-Null
    Request '/pages/published' 404 | Out-Null
    Request '/__axonyx/action?path=%2Fadmin&name=PublishPilotPage' 303 @{ slug = 'published' } $cookie $adminProof | Out-Null
    Assert-PublicPages
    Stop-App
    Run "$PgBin/pg_ctl.exe" @('restart', '-D', $cluster, '-l', $pgLog, '-o', $serverOptions, '-m', 'fast', '-w')
    Start-App
    Request '/setup' 403 | Out-Null
    Assert-PublicPages
    $persisted = Run "$PgBin/psql.exe" ($basePg + @('-U', 'legura_pilot', '-d', 'legura_pilot', '-Atc', "SELECT current_schema(), (SELECT COUNT(*) FROM legura_installation), (SELECT COUNT(*) FROM legura_credentials WHERE password_hash LIKE '$([char]36)argon2id$([char]36)%'), (SELECT COUNT(*) FROM legura_pages WHERE status = 'draft'), (SELECT COUNT(*) FROM legura_pages WHERE status = 'published');"))
    if ($persisted -ne 'legura|1|1|1|1') { throw "Unexpected persistent database state: $persisted" }
    Write-Host 'PASS: installation, authenticated create/publish, anonymous list/detail, draft isolation, app and Postgres restart'
  } finally { Pop-Location }
} finally {
  Stop-App
  if ($dbRunning) { Run "$PgBin/pg_ctl.exe" @('stop', '-D', $cluster, '-m', 'fast', '-w') }
  $client.Dispose()
  Remove-Item Env:PGPASSWORD,Env:PILOT_DB_PASSWORD,Env:AX_SECRET_DB_URL,Env:AX_SECRET_DB_DIALECT,Env:AX_SECRET_DB_TRANSPORT,Env:AX_SECRET_SETUP_TOKEN,Env:AX_SECRET_SESSION_KEY,Env:AX_SECRET_SESSION_COOKIE_SECURE -ErrorAction SilentlyContinue
}
