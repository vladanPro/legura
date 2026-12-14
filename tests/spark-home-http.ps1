# Dot-sourced after Spark sharing checks in the isolated Plugins fixture.
$homeSeo = '/admin/seo/home'
$homeAction = '/__axonyx/action?path=%2Fadmin%2Fseo%2Fhome&name=SaveSparkHomeSettings'
$homeTitle = 'Home <Spark> & "search"'
$homeDescription = 'Homepage <description> & "copy"'
$homePayload = "title=$([Uri]::EscapeDataString($homeTitle))&description=$([Uri]::EscapeDataString($homeDescription))"

function Assert-HomeSeo([string]$Title, [string]$Description) {
  $response = Invoke-Request -Path '/'
  $head = ($response.Body -split '</head>')[0]
  $titles = [regex]::Matches($head, '<title>(.*?)</title>')
  if ($titles.Count -ne 1 -or [Net.WebUtility]::HtmlDecode($titles[0].Groups[1].Value) -ne $Title -or
      (Read-SparkMeta $head 'name' 'description') -ne $Description -or $head -match 'og:image|twitter:image') {
    throw 'Homepage SEO metadata is missing, duplicated, incorrectly escaped or contains a sharing image'
  }
  if ($response.Body -notmatch '<h1 id="legura-home-title">Fixture</h1>') { throw 'SEO changed the visible homepage heading' }
}

$intro = 'Welcome. Explore the latest posts on this site.'
Assert-HomeSeo 'Fixture' $intro
Invoke-Request -Path $homeSeo -Status 403 | Out-Null
Invoke-Request -Path $homeAction -Method POST -Body $homePayload -Headers (Get-Proof) -Status 403 | Out-Null
Invoke-Request -Path $homeAction -Method POST -Body $homePayload -Headers @{ Cookie = $cookie; Origin = $baseUrl; Accept = 'text/html' } -Status 403 | Out-Null
$workspace = Invoke-Request -Path '/admin/seo' -Headers @{ Cookie = $cookie }
$form = Invoke-Request -Path $homeSeo -Headers @{ Cookie = $cookie }
if (!$workspace.Body.Contains('href="/admin/seo/home"') -or !$form.Body.Contains('Save SEO settings') -or $form.Body.Contains('name="noindex"')) {
  throw 'Homepage SEO workspace or two-field form is incorrect'
}
Invoke-Request -Path $homeAction -Method POST -Body $homePayload -Headers $sessionProof -Status 303 | Out-Null
Assert-HomeSeo $homeTitle $homeDescription
$invalidHome = "title=$('x' * 161)&description=Retained+homepage+copy"
$invalidHomeResponse = Invoke-Request -Path $homeAction -Method POST -Body $invalidHome -Headers $sessionProof -Status 422
if (!$invalidHomeResponse.Body.Contains('at most 160') -or !$invalidHomeResponse.Body.Contains('Retained homepage copy')) {
  throw 'Homepage SEO validation did not retain input'
}
Assert-HomeSeo $homeTitle $homeDescription
Stop-Fixture
Start-Fixture
Assert-HomeSeo $homeTitle $homeDescription
Invoke-Request -Path $pluginAction -Method POST -Body 'plugin=spark&enabled=false' -Headers $sessionProof -Status 303 | Out-Null
Invoke-Request -Path $homeSeo -Headers @{ Cookie = $cookie } -Status 404 | Out-Null
Assert-HomeSeo 'Fixture' $intro
Invoke-Request -Path $pluginAction -Method POST -Body 'plugin=spark&enabled=true' -Headers $sessionProof -Status 303 | Out-Null
Assert-HomeSeo $homeTitle $homeDescription
Invoke-Request -Path $homeAction -Method POST -Body 'title=+&description=+' -Headers $sessionProof -Status 303 | Out-Null
Assert-HomeSeo 'Fixture' $intro
Write-Host 'Spark homepage SEO passed: defaults, overrides, native validation, authority, restart, disable/re-enable and reset.'
