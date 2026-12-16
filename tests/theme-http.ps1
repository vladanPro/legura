$themeAction = '/__axonyx/action?path=%2Fadmin%2Fappearance&name=SelectPublicTheme'
$customize = '/admin/appearance/customize'
$modeAction = '/__axonyx/action?path=%2Fadmin%2Fappearance%2Fcustomize&name=SetPublicColorMode'
$paletteAction = '/__axonyx/action?path=%2Fadmin%2Fappearance%2Fcustomize&name=SetPublicPalette'
$homepageAction = '/__axonyx/action?path=%2Fadmin%2Fappearance%2Fcustomize&name=SetHomepage'
$identityAction = '/__axonyx/action?path=%2Fadmin%2Fappearance%2Fcustomize&name=SaveSiteIdentity'
$contactAction = '/__axonyx/action?path=%2Fadmin%2Fsettings&name=SaveSiteContact'

function Assert-Favicon {
  param([string]$Body, [string]$Expected)
  $head = $Body.Split('</head>')[0]
  $icons = [regex]::Matches($head, '<link(?=[^>]*\brel="icon")[^>]*>')
  $href = '\bhref="' + [regex]::Escape($Expected) + '"'
  if ($icons.Count -ne 1 -or $icons[0].Value -notmatch $href) {
    throw "Expected exactly one favicon at $Expected"
  }
}

function Assert-PublicTheme {
  param([string]$Expected, [string]$Mode = 'light', [string]$Palette = '')
  if (!$Palette) { $Palette = if ($Expected -in @('editorial', 'legura')) { 'bronze' } else { 'silver' } }
  $finish = @{ default = 'classic'; editorial = 'alloy'; legura = 'legura'; dinamik = 'classic' }[$Expected]
  foreach ($path in @('/', '/posts', '/categories')) {
    $response = Invoke-Request -Path $path
    if (!$response.Body.Contains('data-legura-public-theme="' + $Expected + '"')) {
      throw "Public theme $Expected was not rendered at $path"
    }
    $frame = '<div(?=[^>]*data-legura-public-theme="' + $Expected + '")(?=[^>]*data-foundry="' + $Palette + '")(?=[^>]*data-foundry-style="' + $finish + '")[^>]*data-foundry-mode="' + $Mode + '"'
    if ($response.Body -notmatch $frame) {
      throw "Public color mode $Mode and palette $Palette were not rendered together at $path"
    }
  }
}

function Assert-ThemePreviews {
  param([string]$Body, [string]$Mode = 'light', [string]$Palette = '')
  $defaults = [ordered]@{ classic = 'silver'; alloy = 'bronze'; legura = 'bronze' }
  foreach ($finish in $defaults.Keys) {
    $expected = if ($Palette) { $Palette } else { $defaults[$finish] }
    $preview = '<div(?=[^>]*class="legura-theme-preview")(?=[^>]*data-foundry="' + $expected + '")(?=[^>]*data-foundry-style="' + $finish + '")(?=[^>]*data-foundry-mode="' + $Mode + '")(?=[^>]*aria-hidden="true")[^>]*>'
    if ([regex]::Matches($Body, $preview).Count -ne 1) {
      throw "Expected one decorative $finish preview in $Mode with palette $expected"
    }
  }
}

Assert-PublicTheme -Expected 'default'
Assert-Favicon -Body (Invoke-Request -Path '/').Body -Expected '/legura-mark.svg'
Invoke-Request -Path '/admin/appearance' -Status 403 | Out-Null
Invoke-Request -Path $customize -Status 403 | Out-Null
Invoke-Request -Path $themeAction -Method POST -Body 'theme=editorial' -Headers (Get-Proof) -Status 403 | Out-Null
Invoke-Request -Path $modeAction -Method POST -Body 'color_mode=dark' -Headers (Get-Proof) -Status 403 | Out-Null
Invoke-Request -Path $paletteAction -Method POST -Body 'palette=gold' -Headers (Get-Proof) -Status 403 | Out-Null
$appearance = Invoke-Request -Path '/admin/appearance' -Headers @{ Cookie = $cookie }
if (!$appearance.Body.Contains('Public themes') -or !$appearance.Body.Contains('>Classic</h2>') -or !$appearance.Body.Contains('Activate Alloy') -or !$appearance.Body.Contains('Activate Legura')) {
  throw 'Admin theme selector did not render all built-in bundles'
}
if ([regex]::Matches($appearance.Body, 'class="ax-badge"[^>]*>\s*Active theme\s*</span>').Count -ne 1) {
  throw 'Expected exactly one active theme badge'
}
Assert-ThemePreviews -Body $appearance.Body
Assert-PublicTheme -Expected 'default'
Invoke-Request -Path $themeAction -Method POST -Body 'theme=editorial' -Headers @{ Cookie = $cookie; Origin = $baseUrl } -Status 403 | Out-Null
Invoke-Request -Path $themeAction -Method POST -Body 'theme=unknown' -Headers $sessionProof -Status 422 | Out-Null
Invoke-Request -Path $modeAction -Method POST -Body 'color_mode=dark' -Headers @{ Cookie = $cookie; Origin = $baseUrl } -Status 403 | Out-Null
Invoke-Request -Path $modeAction -Method POST -Body 'color_mode=system' -Headers $sessionProof -Status 422 | Out-Null
Invoke-Request -Path $modeAction -Method POST -Body 'color_mode=dark' -Headers $sessionProof -Status 303 | Out-Null
Assert-PublicTheme -Expected 'default' -Mode 'dark'
Assert-ThemePreviews -Body (Invoke-Request -Path '/admin/appearance' -Headers @{ Cookie = $cookie }).Body -Mode 'dark'
Invoke-Request -Path $themeAction -Method POST -Body 'theme=editorial' -Headers $sessionProof -Status 303 | Out-Null
Assert-PublicTheme -Expected 'editorial' -Mode 'dark'
$editorial = Invoke-Request -Path '/posts'
if (!$editorial.Body.Contains('legura-editorial-nav') -or !$editorial.Body.Contains('data-foundry="bronze"')) {
  throw 'Editorial layout and palette did not render together'
}
Invoke-Request -Path $paletteAction -Method POST -Body 'palette=gold' -Headers @{ Cookie = $cookie; Origin = $baseUrl } -Status 403 | Out-Null
Invoke-Request -Path $paletteAction -Method POST -Body 'palette=unknown' -Headers $sessionProof -Status 422 | Out-Null
Invoke-Request -Path $paletteAction -Method POST -Body 'palette=gold' -Headers $sessionProof -Status 303 | Out-Null
Assert-PublicTheme -Expected 'editorial' -Mode 'dark' -Palette 'gold'
if ($Posts) {
  & $python.Source -c 'import sqlite3,sys;d=sqlite3.connect(sys.argv[1]);d.execute("UPDATE legura_posts SET status = ? WHERE slug = ?", ("published", "public-story"));d.commit();d.close()' $db
  if ($LASTEXITCODE -ne 0) { throw 'Cannot prepare the isolated published story' }
  $story = Invoke-Request -Path '/posts/public-story'
  if ($story.Body -notmatch '<div(?=[^>]*data-legura-public-theme="editorial")(?=[^>]*data-foundry="gold")[^>]*data-foundry-mode="dark"') {
    throw 'Published story did not use the selected public appearance'
  }
}
$missing = Invoke-Request -Path '/posts/unknown' -Status 404
if (!$missing.Body.Contains('data-legura-public-theme="default"')) {
  throw 'Not-found boundary did not keep its safe default public frame'
}
$appearance = Invoke-Request -Path '/admin/appearance' -Headers @{ Cookie = $cookie }
Assert-ThemePreviews -Body $appearance.Body -Mode 'dark' -Palette 'gold'
$customizer = Invoke-Request -Path $customize -Headers @{ Cookie = $cookie }
if (!$appearance.Body.Contains('Active theme') -or !$appearance.Body.Contains('legura-admin-shell') -or
    $appearance.Body -notmatch 'class="legura-app"[^>]*data-foundry="silver"[^>]*data-foundry-mode="light"' -or
    $customizer.Body -notmatch '<option(?=[^>]*\sselected(?:\s|=|>))[^>]*value="dark"' -or
    $customizer.Body -notmatch '<option(?=[^>]*\sselected(?:\s|=|>))[^>]*value="gold"') {
  throw 'Admin theme selection was not reflected without replacing the admin shell'
}
Stop-Fixture
Start-Fixture
Assert-PublicTheme -Expected 'editorial' -Mode 'dark' -Palette 'gold'
$sessionProof = Get-Proof -Cookie $cookie
Invoke-Request -Path $modeAction -Method POST -Body 'color_mode=light' -Headers $sessionProof -Status 303 | Out-Null
Assert-PublicTheme -Expected 'editorial' -Palette 'gold'
Invoke-Request -Path $themeAction -Method POST -Body 'theme=default' -Headers $sessionProof -Status 303 | Out-Null
Assert-PublicTheme -Expected 'default' -Palette 'gold'
Invoke-Request -Path $paletteAction -Method POST -Body 'palette=theme' -Headers $sessionProof -Status 303 | Out-Null
Assert-PublicTheme -Expected 'default'
Invoke-Request -Path $themeAction -Method POST -Body 'theme=legura' -Headers (Get-Proof) -Status 403 | Out-Null
Invoke-Request -Path $themeAction -Method POST -Body 'theme=legura' -Headers $sessionProof -Status 303 | Out-Null
Assert-PublicTheme -Expected 'legura'
$appearance = Invoke-Request -Path '/admin/appearance' -Headers @{ Cookie = $cookie }
if ($appearance.Body.Contains('Activate Legura') -or !$appearance.Body.Contains('Activate Classic') -or
    !$appearance.Body.Contains('Activate Alloy') -or $appearance.Body -notmatch 'class="legura-app"[^>]*data-foundry="silver"[^>]*data-foundry-mode="light"') {
  throw 'Activating Legura did not update the theme card or changed the admin appearance'
}
Stop-Fixture
Start-Fixture
Assert-PublicTheme -Expected 'legura'
$sessionProof = Get-Proof -Cookie $cookie
Invoke-Request -Path $themeAction -Method POST -Body 'theme=dinamik' -Headers (Get-Proof) -Status 403 | Out-Null
Invoke-Request -Path $themeAction -Method POST -Body 'theme=dinamik' -Headers $sessionProof -Status 303 | Out-Null
Assert-PublicTheme -Expected 'dinamik'
$dinamikHome = (Invoke-Request -Path '/').Body
$dinamikAdmin = (Invoke-Request -Path '/admin/appearance' -Headers @{ Cookie = $cookie }).Body
if (!$dinamikHome.Contains('id="dinamik-title"') -or !$dinamikHome.Contains('https://dinamikplusrasveta.rs/shop/') -or
    (Invoke-Request -Path '/posts').Body.Contains('id="dinamik-title"') -or
    $dinamikAdmin.Contains('Activate Dinamik Plus') -or $dinamikAdmin.Contains('data-legura-public-theme="dinamik"')) {
  throw 'Dinamik did not render its public landing and active card independently of the admin'
}
Invoke-Request -Path '/dinamik-theme.css' | Out-Null
Stop-Fixture
Start-Fixture
Assert-PublicTheme -Expected 'dinamik'
$sessionProof = Get-Proof -Cookie $cookie
Invoke-Request -Path $themeAction -Method POST -Body 'theme=default' -Headers $sessionProof -Status 303 | Out-Null
Assert-PublicTheme -Expected 'default'
if ((Invoke-Request -Path '/').Body.Contains('id="dinamik-title"')) { throw 'Dinamik landing leaked into Classic' }
$homepageFixture = @'
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    db.executemany("INSERT INTO legura_pages(id,title,slug,body,status,trashed) VALUES (?,?,?,?,?,?)", [
        ("homepage-proof", "Welcome fixture", "homepage-proof", "Homepage public body", "published", 0),
        ("draft-proof", "Draft fixture", "draft-proof", "Private homepage draft", "draft", 0),
        ("trash-proof", "Trash fixture", "trash-proof", "Private homepage trash", "draft", 1),
    ])
    db.execute("INSERT INTO legura_posts(id,title,slug,body,status,created_at) VALUES (?,?,?,?,?,?)", (
        "latest-proof", "Latest post fixture", "latest-proof", "Latest post body", "published", "2099-01-01",
    ))
'@
& $python.Source -c $homepageFixture $db
if ($LASTEXITCODE -ne 0) { throw 'Cannot prepare isolated homepage choices' }
$customizer = Invoke-Request -Path $customize -Headers @{ Cookie = $cookie }
if (!$customizer.Body.Contains('Welcome fixture') -or $customizer.Body.Contains('Draft fixture') -or $customizer.Body.Contains('Trash fixture')) {
  throw 'Customize did not offer only published pages'
}
Invoke-Request -Path $homepageAction -Method POST -Body 'page_id=homepage-proof' -Headers (Get-Proof) -Status 403 | Out-Null
Invoke-Request -Path $homepageAction -Method POST -Body 'page_id=homepage-proof' -Headers @{ Cookie = $cookie; Origin = $baseUrl } -Status 403 | Out-Null
foreach ($id in @('draft-proof', 'trash-proof', 'missing-proof')) {
  Invoke-Request -Path $homepageAction -Method POST -Body "page_id=$id" -Headers $sessionProof -Status 422 | Out-Null
}
Invoke-Request -Path $homepageAction -Method POST -Body 'page_id=homepage-proof' -Headers $sessionProof -Status 303 | Out-Null
$customizer = Invoke-Request -Path $customize -Headers @{ Cookie = $cookie }
if ($customizer.Body -notmatch 'class="legura-theme-preview__headline">\s*Welcome fixture\s*<') {
  throw 'Saved preview did not show the selected homepage'
}
$homepageResponse = Invoke-Request -Path '/'
if (!$homepageResponse.Body.Contains('Homepage public body') -or $homepageResponse.Body.Contains('Latest post fixture')) {
  throw 'Selected page was not rendered as the homepage'
}
$layoutAction = '/__axonyx/action?path=%2Fadmin%2Fpages%2Fhomepage-proof%2Fedit&name=SetPageLayout'
$pageEdit = '/admin/pages/homepage-proof/edit'
$pageRoute = '/pages/homepage-proof'
Invoke-Request -Path $layoutAction -Method POST -Body 'id=homepage-proof&layout=wide' -Headers (Get-Proof) -Status 403 | Out-Null
Invoke-Request -Path $layoutAction -Method POST -Body 'id=homepage-proof&layout=wide' -Headers $sessionProof -Status 422 | Out-Null
Invoke-Request -Path $themeAction -Method POST -Body 'theme=dinamik' -Headers $sessionProof -Status 303 | Out-Null
if (!(Invoke-Request -Path '/').Body.Contains('data-page-layout="wide"')) { throw 'Dinamik default was not inherited' }
Invoke-Request -Path $layoutAction -Method POST -Body 'id=homepage-proof&layout=standard' -Headers $sessionProof -Status 303 | Out-Null
if (!(Invoke-Request -Path '/').Body.Contains('data-page-layout="standard"')) { throw 'Explicit page layout did not override the Dinamik default' }
Invoke-Request -Path $layoutAction -Method POST -Body 'id=homepage-proof&layout=wide' -Headers $sessionProof -Status 303 | Out-Null
Invoke-Request -Path $themeAction -Method POST -Body 'theme=default' -Headers $sessionProof -Status 303 | Out-Null
$fallbackHome = (Invoke-Request -Path '/').Body
$editor = (Invoke-Request -Path $pageEdit -Headers @{ Cookie = $cookie }).Body
if (!$fallbackHome.Contains('data-page-layout="standard"') -or !$editor.Contains('The saved Wide layout is unavailable') -or
    !$editor.Contains('Published content: Legura editor')) {
  throw 'Unsupported layout did not fall back without losing the saved selection'
}
Invoke-Request -Path $themeAction -Method POST -Body 'theme=editorial' -Headers $sessionProof -Status 303 | Out-Null
foreach ($path in @('/', $pageRoute)) {
  if (!(Invoke-Request -Path $path).Body.Contains('data-page-layout="wide"')) { throw "Saved Wide layout was not restored at $path" }
}
$editorFixture = @'
import json, sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    for table, text in (
        ("legura_bricktory_publications", "Published Bricktory content"),
        ("legura_bricktory_drafts", "Private Bricktory draft"),
    ):
        document = json.dumps({"version": 1, "blocks": [{"kind": "text", "text": text}]})
        db.execute(f"INSERT INTO {table}(page_id,document) VALUES (?,?)", ("homepage-proof", document))
'@
& $python.Source -c $editorFixture $db
if ($LASTEXITCODE -ne 0) { throw 'Cannot prepare isolated Bricktory documents' }
Invoke-Request -Path $layoutAction -Method POST -Body 'id=homepage-proof&layout=inherit' -Headers $sessionProof -Status 303 | Out-Null
foreach ($path in @('/', $pageRoute)) {
  $publishedLayout = (Invoke-Request -Path $path).Body
  if (!$publishedLayout.Contains('Published Bricktory content') -or $publishedLayout.Contains('Private Bricktory draft')) {
    throw "Changing presentation altered published editor content at $path"
  }
}
$editor = (Invoke-Request -Path $pageEdit -Headers @{ Cookie = $cookie }).Body
if (!$editor.Contains('Published content: Bricktory')) { throw 'The editor misidentified the published content source' }
& $python.Source -c 'import sqlite3,sys; d=sqlite3.connect(sys.argv[1]); d.execute("DELETE FROM legura_bricktory_publications WHERE page_id=?", ("homepage-proof",)); d.execute("DELETE FROM legura_bricktory_drafts WHERE page_id=?", ("homepage-proof",)); d.commit()' $db
if ($LASTEXITCODE -ne 0) { throw 'Cannot clear isolated Bricktory documents' }
Invoke-Request -Path $themeAction -Method POST -Body 'theme=default' -Headers $sessionProof -Status 303 | Out-Null
Write-Host 'Legura page layout HTTP passed: inherited defaults, overrides, protected mutation, fallback and recovery after theme switch.'
Stop-Fixture
Start-Fixture
$sessionProof = Get-Proof -Cookie $cookie
if (!(Invoke-Request -Path '/').Body.Contains('Homepage public body')) { throw 'Homepage selection did not persist' }
& $python.Source -c 'import sqlite3,sys; d=sqlite3.connect(sys.argv[1]); d.execute("UPDATE legura_pages SET status = ? WHERE id = ?", ("draft","homepage-proof")); d.commit(); d.close()' $db
if ($LASTEXITCODE -ne 0) { throw 'Cannot unpublish the isolated homepage' }
$homepageResponse = Invoke-Request -Path '/'
if ($homepageResponse.Body.Contains('Homepage public body') -or !$homepageResponse.Body.Contains('Latest post fixture')) {
  throw 'Unpublished homepage did not safely fall back'
}
$customizer = Invoke-Request -Path $customize -Headers @{ Cookie = $cookie }
if ($customizer.Body -notmatch 'class="legura-theme-preview__headline">\s*Latest posts\s*<') {
  throw 'Saved preview did not follow the public homepage fallback'
}
Invoke-Request -Path $homepageAction -Method POST -Body 'page_id=' -Headers $sessionProof -Status 303 | Out-Null
& $python.Source -c 'import sqlite3,sys; d=sqlite3.connect(sys.argv[1]); assert d.execute("SELECT homepage_page_id FROM legura_public_theme WHERE id=1").fetchone() == (None,); d.execute("DELETE FROM legura_pages WHERE id IN (?, ?, ?)", ("homepage-proof", "draft-proof", "trash-proof")); d.execute("DELETE FROM legura_posts WHERE id = ?", ("latest-proof",)); d.commit()' $db
if ($LASTEXITCODE -ne 0) { throw 'Latest posts did not clear the selected page' }
Write-Host 'Legura public themes HTTP passed: Classic, Alloy, Legura, Dinamik, authorization, CSRF, independent overrides and restart persistence.'
Write-Host 'Legura Customize HTTP passed: published homepage selection, restart persistence, safe fallback and reset.'
$contactForm = 'legura_url=https%3A%2F%2Fadmin.example.test&site_address=https%3A%2F%2Fpublic.example.test&admin_email=fixture-contact%40example.test'
$identityForm = 'site_title=Workshop+journal&tagline=Built+in+Legura&site_icon=%2Fassets%2Fworkshop-icon.png'
Invoke-Request -Path $contactAction -Method POST -Body $contactForm -Headers $sessionProof -Status 303 | Out-Null
Invoke-Request -Path $identityAction -Method POST -Body $identityForm -Headers (Get-Proof) -Status 403 | Out-Null
Invoke-Request -Path $identityAction -Method POST -Body $identityForm -Headers @{ Cookie = $cookie; Origin = $baseUrl } -Status 403 | Out-Null
Invoke-Request -Path $identityAction -Method POST -Body 'site_title=Not+saved&site_icon=%2F%2Felsewhere.test%2Ficon.png' -Headers $sessionProof -Status 422 | Out-Null
if ((Invoke-Request -Path '/').Body.Contains('Not saved')) { throw 'Rejected branding was persisted' }
Invoke-Request -Path $identityAction -Method POST -Body $identityForm -Headers $sessionProof -Status 303 | Out-Null
$branding = Invoke-Request -Path $customize -Headers @{ Cookie = $cookie }
$contact = Invoke-Request -Path '/admin/settings' -Headers @{ Cookie = $cookie }
$homepageResponse = Invoke-Request -Path '/'
if (!$branding.Body.Contains('Workshop journal') -or !$branding.Body.Contains('Built in Legura') -or
    $branding.Body.Contains('fixture-contact@example.test') -or !$contact.Body.Contains('fixture-contact@example.test') -or
    !$homepageResponse.Body.Contains('Workshop journal') -or !$homepageResponse.Body.Contains('Built in Legura')) {
  throw 'Branding and operational settings did not remain independent'
}
Write-Host 'Legura Customize identity HTTP passed: imports no contact data, rejects invalid icon paths and renders saved branding.'
foreach ($path in @('/', '/posts', '/categories')) {
  Assert-Favicon -Body (Invoke-Request -Path $path).Body -Expected '/assets/workshop-icon.png'
}
Assert-Favicon -Body $contact.Body -Expected '/legura-mark.svg'
Assert-Favicon -Body (Invoke-Request -Path '/login').Body -Expected '/legura-mark.svg'
Assert-Favicon -Body (Invoke-Request -Path '/posts/not-a-real-story' -Status 404).Body -Expected '/legura-mark.svg'
Invoke-Request -Path $identityAction -Method POST -Body 'site_title=Workshop+journal&tagline=Built+in+Legura&site_icon=' -Headers $sessionProof -Status 303 | Out-Null
Assert-Favicon -Body (Invoke-Request -Path '/').Body -Expected '/legura-mark.svg'
Write-Host 'Legura favicon HTTP passed: saved public icon, unchanged backoffice and fallback after clearing.'
