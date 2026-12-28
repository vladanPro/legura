# Called by postgres-baseline.ps1 -Cms with its isolated loopback database.
param([Parameter(Mandatory)][string] $AxCli, [Parameter(Mandatory)][string] $Artifacts, [int] $Port, [string] $BuildTarget, [string] $PgBin, [switch] $Recovery)
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot
foreach ($file in @('.env', '.env.local', '.env.production')) {
  if (Test-Path -LiteralPath (Join-Path $project $file)) { throw 'Run the CMS proof from a dedicated checkout with no .env configuration' }
}
if ($env:AX_SECRET_DB_DIALECT -cne 'postgres' -or $env:AX_SECRET_DB_URL -cnotmatch '^postgresql://legura_test:[0-9a-f]+@127\.0\.0\.1:[0-9]+/postgres\?sslmode=disable$') {
  throw 'Expected the isolated PostgreSQL baseline cluster'
}
$env:AX_SECRET_SESSION_KEY = [guid]::NewGuid().ToString('N') + [guid]::NewGuid().ToString('N')
$env:AX_SECRET_SETUP_TOKEN = [guid]::NewGuid().ToString('N')
$env:AX_SECRET_SESSION_COOKIE_SECURE = 'false'
$env:AX_SECRET_MEDIA_DRIVER = 'local'
$env:AX_SECRET_MEDIA_ROOT = Join-Path $Artifacts 'media'
$env:AX_SECRET_MEDIA_STORE_ID = 'local-media'
[IO.Directory]::CreateDirectory($env:AX_SECRET_MEDIA_ROOT) | Out-Null
$env:AXONYX_HOST = '127.0.0.1'
$env:AXONYX_PORT = "$Port"
$env:CARGO_TARGET_DIR = if ($BuildTarget) { [IO.Path]::GetFullPath($BuildTarget) } else { Join-Path $Artifacts 'target' }
$suffix = if ($IsWindows) { '.exe' } else { '' }
$base = "http://127.0.0.1:$Port"
$handler = [Net.Http.HttpClientHandler]::new()
$handler.AllowAutoRedirect = $false
$handler.UseProxy = $false
$handler.UseCookies = $false
$client = [Net.Http.HttpClient]::new($handler)
$client.Timeout = [TimeSpan]::FromSeconds(5)
$process = $null

function Send([string] $Path, [hashtable] $Fields, [string] $Cookie = '', [string] $Proof = '', [byte[]] $Image) {
  $method = if ($null -eq $Fields -and !$Image) { [Net.Http.HttpMethod]::Get } else { [Net.Http.HttpMethod]::Post }
  $request = [Net.Http.HttpRequestMessage]::new($method, "$base$Path")
  try {
    $request.Headers.Add('Origin', $base)
    $request.Headers.Add('Accept', 'text/html')
    if ($Cookie) { $request.Headers.Add('Cookie', $Cookie) }
    if ($Proof) { $request.Headers.Add('X-Axonyx-CSRF', $Proof) }
    if ($Image) {
      $form = [Net.Http.MultipartFormDataContent]::new()
      $form.Add([Net.Http.ByteArrayContent]::new($Image), 'image', 'test.jpg')
      $request.Content = $form
    } elseif ($null -ne $Fields) {
      $body = ($Fields.GetEnumerator() | ForEach-Object { "$($_.Key)=$([uri]::EscapeDataString([string]$_.Value))" }) -join '&'
      $request.Content = [Net.Http.StringContent]::new($body, [Text.Encoding]::UTF8, 'application/x-www-form-urlencoded')
    }
    $response = $client.SendAsync($request).GetAwaiter().GetResult()
    try {
      $cookies = @()
      if ($response.Headers.Contains('Set-Cookie')) { $cookies = @($response.Headers.GetValues('Set-Cookie') | ForEach-Object { $_.Split(';')[0] }) }
      return @{ Status = [int]$response.StatusCode; Cookies = $cookies; Location = [string]$response.Headers.Location; Body = $response.Content.ReadAsStringAsync().GetAwaiter().GetResult() }
    } finally { $response.Dispose() }
  } finally { $request.Dispose() }
}

function Expect([hashtable] $Response, [int] $Status, [string] $Step) {
  if ($Response.Status -ne $Status) { throw "${Step}: expected HTTP $Status, got $($Response.Status); see $Artifacts/cms.err" }
}

function Start-Cms {
  $options = @{
    FilePath = Join-Path $env:CARGO_TARGET_DIR "release/axonyx-production$suffix"
    WorkingDirectory = $project
    RedirectStandardError = Join-Path $Artifacts 'cms.err'
    RedirectStandardOutput = Join-Path $Artifacts 'cms.out'
    PassThru = $true
  }
  if ($IsWindows) { $options.WindowStyle = 'Hidden' }
  $script:process = Start-Process @options
  for ($i = 0; $i -lt 60; $i++) {
    if ($script:process.HasExited) { throw "Actual Legura server failed to start; see $Artifacts/cms.err" }
    try { if ((Send '/__axonyx/health').Status -eq 200) { return } } catch { }
    Start-Sleep -Milliseconds 250
  }
  throw "Actual Legura server did not become ready; see $Artifacts/cms.err"
}

function Stop-Cms {
  if ($script:process -and !$script:process.HasExited) { Stop-Process -Id $script:process.Id; $script:process.WaitForExit() }
}

function Invoke-Maintenance([string[]] $Arguments, [switch] $Refused) {
  $result = & $maintenance @Arguments 2>&1
  if ($Refused) {
    if ($LASTEXITCODE -eq 0) { throw 'Unsafe backup or restore was unexpectedly accepted' }
  } elseif ($LASTEXITCODE -ne 0) {
    throw "PostgreSQL maintenance failed: $($result -join ' ')"
  }
}

function Test-Recovery([string] $ImageKey, [string] $OwnerPassword, [string] $SourceCookie) {
  $maintenance = Join-Path $env:CARGO_TARGET_DIR "debug/legura-maintenance$suffix"
  $bundle = Join-Path $Artifacts 'postgres-backup'
  $recoveredMedia = Join-Path $Artifacts 'recovered-media'
  $sourceUrl = $env:AX_SECRET_DB_URL
  $sourceMedia = $env:AX_SECRET_MEDIA_ROOT
  $sourceSession = $env:AX_SECRET_SESSION_KEY
  Stop-Cms
  try {
    Invoke-Maintenance @('postgres-backup', $PgBin, 'local-media', $sourceMedia, $bundle, '--offline')
    Invoke-Maintenance @('postgres-verify', $bundle)
    Invoke-Maintenance @('postgres-backup', $PgBin, 'local-media', $sourceMedia, $bundle, '--offline') -Refused
    Invoke-Maintenance @('postgres-restore', $PgBin, $bundle, 'postgres', $recoveredMedia, '--offline') -Refused
    if (Test-Path -LiteralPath $recoveredMedia) { throw 'Refused existing database touched the media destination' }
    Invoke-Maintenance @('postgres-restore', $PgBin, $bundle, 'must_not_exist', $sourceMedia, '--offline') -Refused
    $damaged = Join-Path $Artifacts 'damaged-bundle'
    Copy-Item -LiteralPath $bundle -Destination $damaged -Recurse
    [IO.File]::AppendAllText((Join-Path $damaged "media/$ImageKey"), 'tampered')
    Invoke-Maintenance @('postgres-verify', $damaged) -Refused
    Invoke-Maintenance @('postgres-restore', $PgBin, $damaged, 'damaged_restore', $recoveredMedia, '--offline') -Refused
    if (Test-Path -LiteralPath $recoveredMedia) { throw 'Refused damaged bundle touched the media destination' }
    Invoke-Maintenance @('postgres-restore', $PgBin, $bundle, 'legura_recovered', $recoveredMedia, '--offline')
    Invoke-Maintenance @('postgres-restore', $PgBin, $bundle, 'legura_recovered', (Join-Path $Artifacts 'second-media'), '--offline') -Refused
    if ((Get-FileHash -LiteralPath (Join-Path $sourceMedia $ImageKey)).Hash -ne (Get-FileHash -LiteralPath (Join-Path $recoveredMedia $ImageKey)).Hash) { throw 'Restored private bytes differ from the source' }

    $env:AX_SECRET_DB_URL = $sourceUrl.Replace('/postgres?', '/legura_recovered?')
    $env:AX_SECRET_MEDIA_ROOT = $recoveredMedia
    $env:AX_SECRET_SESSION_KEY = [guid]::NewGuid().ToString('N') + [guid]::NewGuid().ToString('N')
    Start-Cms
    Expect (Send '/setup') 403 'Restored installation is already configured'
    Expect (Send '/admin' -Cookie $SourceCookie) 403 'Source session is not usable'
    Expect (Send '/pages/private-test') 404 'Restored draft is private'
    Expect (Send "/api/media/$ImageKey") 403 'Restored image is private'
    $page = Send '/pages/about'
    Expect $page 200 'Restored public page'
    if ($page.Body -notmatch 'PostgreSQL Bricktory proof') { throw 'Restored publication is missing' }
    $csrf = Send '/__axonyx/csrf'
    $signedIn = Send '/__axonyx/action?path=%2Flogin&name=SignIn' @{ email = 'owner@example.test'; password = $OwnerPassword } ($csrf.Cookies -join '; ') ($csrf.Body | ConvertFrom-Json).token
    Expect $signedIn 303 'Restored owner sign-in'
    Expect (Send "/api/media/$ImageKey" -Cookie ($signedIn.Cookies -join '; ')) 200 'Restored owner media access'
    Write-Host 'PASS: PostgreSQL and media backup, tamper/no-clobber checks, and real CMS startup from restored data'
  } finally {
    Stop-Cms
    $env:AX_SECRET_DB_URL = $sourceUrl
    $env:AX_SECRET_MEDIA_ROOT = $sourceMedia
    $env:AX_SECRET_SESSION_KEY = $sourceSession
  }
  Start-Cms
  Expect (Send "/api/media/$ImageKey" -Cookie $SourceCookie) 200 'Source data and session remain intact'
}

Push-Location $project
try {
  & ./scripts/editor-assets.ps1 -Task install
  & $AxCli build --clean --compiled
  if ($LASTEXITCODE -ne 0) { throw 'Actual Legura build failed' }
  if ($Recovery) {
    & cargo build --locked --bin legura-maintenance
    if ($LASTEXITCODE -ne 0) { throw 'PostgreSQL maintenance tool build failed' }
  }
  Start-Cms
  Expect (Send '/setup') 200 'Setup page'
  $preLogin = Send '/__axonyx/csrf'
  Expect $preLogin 200 'Anonymous CSRF'
  $password = [guid]::NewGuid().ToString('N')
  $installed = Send '/__axonyx/action?path=%2Fsetup&name=Install' @{ siteName = 'Legura PostgreSQL'; email = 'owner@example.test'; password = $password; setupToken = $env:AX_SECRET_SETUP_TOKEN; starter = 'basic' } ($preLogin.Cookies -join '; ') ($preLogin.Body | ConvertFrom-Json).token
  Expect $installed 303 'Install'
  if ($installed.Location -ne '/admin') { throw 'Unexpected install redirect' }
  Expect (Send '/admin' -Cookie ($installed.Cookies -join '; ')) 200 'Admin after installation'
  Expect (Send '/pages/about') 200 'Starter About page'
  Expect (Send '/admin/pages' -Cookie ($installed.Cookies -join '; ')) 200 'Page list'
  $loginCsrf = Send '/__axonyx/csrf'
  $login = Send '/__axonyx/action?path=%2Flogin&name=SignIn' @{ email = 'OWNER@example.test'; password = $password } ($loginCsrf.Cookies -join '; ') ($loginCsrf.Body | ConvertFrom-Json).token
  Expect $login 303 'Case-insensitive sign-in'
  $cookie = $login.Cookies -join '; '
  $proof = ((Send '/__axonyx/csrf' -Cookie $cookie).Body | ConvertFrom-Json).token
  Expect (Send '/__axonyx/action?path=%2Fadmin%2Fpages%2Fnew&name=CreatePage' @{ title = 'Private test page'; slug = 'private-test'; body = 'A draft is not a public page.'; editor = 'pages' } $cookie $proof) 303 'Create draft'
  Expect (Send '/pages/private-test') 404 'Anonymous draft request'
  $pageList = Send '/admin/pages' -Cookie $cookie
  Expect $pageList 200 'Owner sees draft'
  if ($pageList.Body -notmatch 'Private test page') { throw 'Created draft not found in admin list' }
  Expect (Send '/admin/plugins' -Cookie $cookie) 200 'Plugin catalog'
  Expect (Send '/__axonyx/action?path=%2Fadmin%2Fplugins&name=SetPluginEnabled' @{ plugin = 'spark'; enabled = 'true' } $cookie $proof) 303 'Enable Spark'
  Expect (Send '/__axonyx/action?path=%2Fadmin%2Fseo%2Fhome&name=SaveSparkHomeSettings' @{ title = 'Postgres homepage SEO'; description = 'Native Spark is backed by PostgreSQL.' } $cookie $proof) 303 'Write Spark settings'
  $homePage = Send '/'
  Expect $homePage 200 'Public home'
  if ($homePage.Body -notmatch 'Postgres homepage SEO') { throw 'Spark settings did not reach the homepage' }
  Expect (Send '/__axonyx/action?path=%2Fadmin%2Fplugins&name=SetPluginEnabled' @{ plugin = 'bricktory'; enabled = 'true' } $cookie $proof) 303 'Enable Bricktory'
  $aboutId = '00000000-0000-4000-8000-000000000001'
  $bricktory = "/__axonyx/action?path=%2Fadmin%2Fbricktory%2F$aboutId&name="
  $document = '{"version":1,"blocks":[{"kind":"heading","text":"PostgreSQL Bricktory proof"}]}'
  Expect (Send ($bricktory + 'SaveBricktoryDraft') @{ id = $aboutId; document = $document } $cookie $proof) 303 'Save Bricktory draft'
  if ((Send '/pages/about').Body -match 'PostgreSQL Bricktory proof') { throw 'Bricktory draft leaked' }
  Expect (Send ($bricktory + 'PublishBricktoryLayout') @{ id = $aboutId; expected_document = $document } $cookie $proof) 303 'Publish Bricktory draft'
  if ((Send '/pages/about').Body -notmatch 'PostgreSQL Bricktory proof') { throw 'Bricktory publication is not visible' }
  Expect (Send '/admin/media' -Cookie $cookie) 200 'Media library'
  $image = [IO.File]::ReadAllBytes((Join-Path $project 'public/plugins/bricktory-preview.jpg'))
  Expect (Send '/__axonyx/action?path=%2Fadmin%2Fmedia&name=UploadLibraryImageAndReturn' -Cookie $cookie -Proof $proof -Image $image) 303 'Upload private media'
  $objects = @(Get-ChildItem -LiteralPath $env:AX_SECRET_MEDIA_ROOT -File)
  if ($objects.Count -ne 1 -or $objects[0].Name -cnotmatch '^[0-9a-f]{64}$') { throw 'Expected one private media object' }
  $key = $objects[0].Name
  Expect (Send "/api/media/$key") 403 'Anonymous media read'
  Expect (Send "/api/media/$key" -Cookie $cookie) 200 'Owner media read'
  Stop-Cms
  Start-Cms
  Expect (Send '/admin/pages' -Cookie $cookie) 200 'Session after application restart'
  Expect (Send '/pages/private-test') 404 'Anonymous draft after application restart'
  Expect (Send "/api/media/$key" -Cookie $cookie) 200 'Owner media read after restart'
  if ($Recovery) { Test-Recovery $key $password $cookie }
  $proof = ((Send '/__axonyx/csrf' -Cookie $cookie).Body | ConvertFrom-Json).token
  Expect (Send '/__axonyx/action?path=%2Fadmin%2Fmedia&name=DeleteMedia' @{ id = $key; confirmation = 'delete' } $cookie $proof) 303 'Delete unreferenced media'
  Expect (Send "/api/media/$key" -Cookie $cookie) 404 'Deleted media read'
  if (Test-Path -LiteralPath $objects[0].FullName) { throw 'Deleted media object is still on disk' }
  $newPassword = [guid]::NewGuid().ToString('N')
  Expect (Send '/__axonyx/action?path=%2Fadmin%2Fprofile&name=ChangeProfilePassword' @{ currentPassword = $password; password = $newPassword; confirmPassword = $newPassword } $cookie $proof) 303 'Change account password'
  Expect (Send '/admin' -Cookie $cookie) 403 'Old session revoked after password change'
  $afterChange = Send '/__axonyx/csrf'
  Expect (Send '/__axonyx/action?path=%2Flogin&name=SignIn' @{ email = 'owner@example.test'; password = $newPassword } ($afterChange.Cookies -join '; ') ($afterChange.Body | ConvertFrom-Json).token) 303 'New password sign-in'
  if (Get-ChildItem -LiteralPath $project -File -Recurse -Include '*.db','*.sqlite','*.sqlite3' | Select-Object -First 1) { throw 'Unexpected SQLite file in the isolated checkout' }
  Write-Host 'PASS: actual Legura compiled server, PostgreSQL install, login, admin/pages, public starter, draft isolation and app restart'
} finally {
  Stop-Cms
  $client.Dispose()
  Pop-Location
}
