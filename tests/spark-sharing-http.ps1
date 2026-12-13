# Runs only inside smoke-auth.ps1's disposable compiled fixture.
function Read-SparkSitemap {
  $response = Invoke-Request -Path '/sitemap.xml' -Headers @{ Host = 'attacker.invalid'; 'If-None-Match' = '*' }
  if ($response.Headers['Content-Type'] -notmatch '^application/xml;\s*charset=utf-8$' -or
      (($response.Headers['Cache-Control'] -split '\s*,\s*' | Sort-Object) -join ',') -ne 'no-store,private' -or
      $response.Headers['X-Content-Type-Options'] -ne 'nosniff' -or
      $response.Headers['Content-Disposition'] -ne 'inline') { throw 'Sitemap transport headers are incorrect' }
  $document = [xml]$response.Body
  if ($document.DocumentElement.NamespaceURI -ne 'http://www.sitemaps.org/schemas/sitemap/0.9') { throw 'Sitemap namespace is missing' }
  $urls = @($document.urlset.url | ForEach-Object { [string]$_.loc })
  if ($urls -match 'attacker.invalid|/admin|api/media|spark-private') { throw 'Sitemap exposed private or request-host URLs' }
  return $urls
}

function Read-SparkMeta([string]$Head, [string]$Attribute, [string]$Name) {
  $pattern = '<meta(?=[^>]*' + $Attribute + '="' + [regex]::Escape($Name) + '")(?=[^>]*content="([^"]*)")[^>]*>'
  $matches = [regex]::Matches($Head, $pattern)
  if ($matches.Count -ne 1) { throw "Expected one $Name tag, got $($matches.Count)" }
  return [Net.WebUtility]::HtmlDecode($matches[0].Groups[1].Value)
}

Invoke-Request -Path '/sitemap.xml' -Status 500 | Out-Null
$contactAction = '/__axonyx/action?path=%2Fadmin%2Fsettings&name=SaveSiteContact'
$contact = 'admin_email=' + [Uri]::EscapeDataString($identity.email)
Invoke-Request -Path $contactAction -Method POST -Body ($contact + '&site_address=https%3A%2F%2Fexample.test%2Fjournal%2F') -Headers $sessionProof -Status 303 | Out-Null
$seedSharing = @'
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    db.execute("INSERT INTO legura_posts(id,title,slug,body,status) VALUES (?,?,?,?,?)", ("spark-share", "Sharing & title", "spark-share-story", "Sharing excerpt", "published"))
    db.execute("INSERT INTO legura_pages(id,title,slug,body,status) VALUES (?,?,?,?,?)", ("spark-private", "Private share", "spark-private", "Private metadata", "draft"))
'@
& $python.Source -c $seedSharing $db
if ($LASTEXITCODE -ne 0) { throw 'Could not seed isolated sharing fixtures' }
try {
  $urls = Read-SparkSitemap
  if ($urls -notcontains 'https://example.test/journal/' -or $urls -contains 'https://example.test/journal/pages/plugin-page' -or $urls -notcontains 'https://example.test/journal/posts/spark-share-story') { throw 'Sitemap did not honor published/noindex state' }
  Invoke-Request -Path '/pages/spark-private' -Status 404 | Out-Null
  $public = Invoke-Request -Path '/pages/plugin-page?lang=sr-Latn&ref=tracking'
  $head = ($public.Body -split '</head>')[0]
  if ((Read-SparkMeta $head 'property' 'og:title') -ne $seoTitle -or
      (Read-SparkMeta $head 'property' 'og:description') -ne 'Spark description' -or
      (Read-SparkMeta $head 'property' 'og:url') -ne 'https://example.test/journal/pages/plugin-page' -or
      (Read-SparkMeta $head 'property' 'og:type') -ne 'website' -or
      (Read-SparkMeta $head 'name' 'twitter:card') -ne 'summary' -or
      (Read-SparkMeta $head 'name' 'twitter:title') -ne $seoTitle -or
      $head -match 'og:image|twitter:image|/api/media/') { throw 'Page sharing metadata is incorrect or exposes an ungranted image' }
  $post = Invoke-Request -Path '/posts/spark-share-story?ref=tracking'
  $postHead = ($post.Body -split '</head>')[0]
  if ((Read-SparkMeta $postHead 'property' 'og:type') -ne 'article' -or
      (Read-SparkMeta $postHead 'property' 'og:title') -ne 'Sharing & title | Fixture' -or
      (Read-SparkMeta $postHead 'property' 'og:url') -ne 'https://example.test/journal/posts/spark-share-story') { throw 'Post sharing defaults are incorrect' }
  Invoke-Request -Path $seoAction -Method POST -Body ($seoBody.Replace('noindex=1','noindex=0')) -Headers $sessionProof -Status 303 | Out-Null
  if ((Read-SparkSitemap) -notcontains 'https://example.test/journal/pages/plugin-page') { throw 'Clearing noindex did not update the sitemap' }
  & $python.Source -c 'import sqlite3,sys;d=sqlite3.connect(sys.argv[1]);d.execute("UPDATE legura_posts SET status=? WHERE id=?",("draft","spark-share"));d.commit();d.close()' $db
  if ($LASTEXITCODE -ne 0) { throw 'Could not unpublish isolated sharing post' }
  Invoke-Request -Path '/posts/spark-share-story' -Status 404 | Out-Null
  if ((Read-SparkSitemap) -contains 'https://example.test/journal/posts/spark-share-story') { throw 'Unpublished post remained in sitemap' }
  Stop-Fixture
  Start-Fixture
  if ((Read-SparkSitemap) -notcontains 'https://example.test/journal/pages/plugin-page') { throw 'Sitemap state did not survive restart' }
  Invoke-Request -Path $pluginAction -Method POST -Body 'plugin=spark&enabled=false' -Headers $sessionProof -Status 303 | Out-Null
  Invoke-Request -Path '/sitemap.xml' -Status 404 | Out-Null
  $disabled = Invoke-Request -Path '/pages/plugin-page'
  if (($disabled.Body -split '</head>')[0] -match 'og:title|og:description|og:url|twitter:card|twitter:title') { throw 'Disabled Spark still emits sharing metadata' }
  Invoke-Request -Path $pluginAction -Method POST -Body 'plugin=spark&enabled=true' -Headers $sessionProof -Status 303 | Out-Null
  Read-SparkSitemap | Out-Null
} finally {
  & $python.Source -c 'import sqlite3,sys;d=sqlite3.connect(sys.argv[1]);d.execute("DELETE FROM legura_posts WHERE id=?",("spark-share",));d.execute("DELETE FROM legura_pages WHERE id=?",("spark-private",));d.commit();d.close()' $db
  if ($LASTEXITCODE -ne 0) { throw 'Could not clear isolated sharing fixtures' }
  Invoke-Request -Path $contactAction -Method POST -Body ($contact + '&site_address=') -Headers $sessionProof -Status 303 | Out-Null
}
Write-Host 'Spark sitemap/sharing HTTP passed: parsed XML, MIME, no-store, canonical host, noindex changes, draft/unpublish privacy, escaped social tags, restart and disable/re-enable.'
