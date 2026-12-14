# Spark SEO V0

Spark is Legura's first-party SEO plugin, developed in bounded steps. It is not
an integration with Yoast, and does not promise search rankings or a score.

## Domain foundation

The Rust domain module validates optional title (160 characters), description
(320 characters), and noindex choices. Empty values inherit the content title
and the existing Unicode-safe plain-text excerpt. Overrides are normalized and
rejected when too long, never silently truncated. Limits are editorial/storage
policy, not a claim about search engine display lengths.

The sitemap builder reads currently published posts and non-trashed published
pages in one SQLite statement, includes the configured site root, and shares
canonical URL rules with existing public metadata. It XML-escapes URLs, produces
stable ordering, fails on unavailable schema or invalid configuration, and
refuses oversized output rather than silently dropping content. It does not
invent last-modified dates or use the incoming request Host as site authority.

`cargo test --locked --lib spark_seo::tests` exercises this isolated foundation.
These are domain/database tests, not public HTTP or browser acceptance.

## Settings and public metadata (development 0.0.11)

Migration 029 preserves existing Bricktory activation and adds default-off Spark
activation plus separate post/page SEO tables with cascading content references.
It refuses rollback while SEO choices or a Spark activation decision remain.
Published migration 028 is unchanged. The development reader explicitly accepts
known 0.0.1 through 0.0.10 backups; the 0.0.10 reader rejects 0.0.11 backups.
This is a source-development version, not a published installer or upgrade.

Administrators enable Spark in Plugins. Active Administrators and Editors can
open Spark SEO from a saved post/page editor. Settings are saved separately from
content; changes apply immediately to an already published item. Empty values
restore defaults. Native save/load services recheck the active role, current
activation and non-trashed target. Writes use an immediate transaction and do not
change content or publication status. The shared fields component uses Foundry
Input/Select with native POST forms and standard CSRF/field-error behavior.

Public post/page loaders use one typed Spark presentation boundary and existing
escaped Head elements. SEO titles never replace the article's visible heading.
Disabling restores baseline title/description/canonical behavior and removes
Spark's robots directive, while retaining choices. Noindex is not privacy: draft
publication guards remain mandatory. Standalone page fallback uses the published
Bricktory excerpt, never its private editing document.

Spark serves `GET /sitemap.xml` anonymously only while active. Configure the
absolute **Site address** in Settings first; a missing or invalid address gives
a fixed no-store 500, not guessed URLs based on the request Host. Inactive Spark
returns 404. A read transaction spans activation, configuration and the current
published/non-trashed/noindex projection. Responses are UTF-8 XML, inline,
private/no-store and nosniff. They have an 8 MiB native body budget and at most
50,000 URLs including the root; oversized output fails rather than truncating.
Index splitting and additional sitemap kinds are later work.

Public posts/pages also emit escaped Open Graph and Twitter card fields from
the same resolved title, description and canonical URL. Tracking/query arguments
never enter sharing URLs. Posts use article type; pages use website. Without an
image they emit a summary card. Only a currently selected post-image URL returned
by the existing verified public image presentation can become an absolute social
image URL. Spark rechecks the association, rejects media-library/arbitrary URLs,
and uses the configured address including any base path. The image endpoint
continues to recheck publication on every read. Private drafts never acquire a
public sharing page. Platforms can cache previous previews independently of us.

Disabling removes Spark's sharing tags and sitemap endpoint without deleting
settings. Runtime 0.9.4 supplies bounded XML responses through the complete Binary
finalization/validation boundary; CLI 0.8.18 dispatches declared backend paths
outside /api while preserving CSRF admission. Core remains 0.9.1 and no schema
migration was added here. Runtime 0.9.3 alone is insufficient for compiled XML.

## Homepage SEO

While Spark is active, administrators can open **Spark SEO > Edit homepage SEO**
and save a title and description for `/`. Empty or whitespace-only fields
independently fall back to the site title and the site tagline (or the localized
welcome text when the tagline is empty). The overrides are separate from the SEO
of any page selected as the homepage; they do not change the visible heading,
body, chosen homepage, or indexing. Disabling Spark restores these defaults
without discarding saved overrides. No homepage sharing image is added.

Migration 030 adds a singleton settings table without rewriting migration 029
or reshaping existing data. Rollback refuses to discard saved homepage overrides;
clearing both fields in the form removes the override row. The native upgrade
rehearsal includes homepage SEO in its live archive and restart checks. This
passed locally on Windows from the published 0.0.10 archive with only migrations
029 and 030 applied. The restored homepage served the saved title and
description again after restart.

Verification commands:

```sh
cargo test --locked --lib
cargo clippy --locked --lib -- -D warnings
pwsh -File scripts/smoke-auth.ps1 -Plugins -Users -Posts -Theme -BackupRestore -ToolPath PATH_TO_CLI_0_8_18
# Start a matching local WebDriver and configure AEGIS_WEBDRIVER_URL first.
pwsh -File scripts/smoke-auth.ps1 -PostsTableAegis -ToolPath PATH_TO_CLI_0_8_18
```

Library tests cover authority, activation changes, target lookup, validation,
deletion cascades, retained choices, SQLite backup/reopen, public metadata and
loss-refusing rollback. The compiled HTTP smoke exercises native settings forms,
CSRF rejection, escaped head output, native 422 retention, disable/re-enable and
restart. It runs against disposable databases, not the operator installation.
Passing source tests does not substitute for both native archive upgrade gates.

The Rust/Aegis browser suite also exercises Spark with page JavaScript enabled
and disabled. It saves the site address and SEO choices through real forms,
checks server validation and retained input, and verifies the mobile form at
320/390 px. A separate anonymous browser checks draft and admin denial, escaped
sharing fields after publishing, query-free canonical URLs, live noindex sitemap
membership, deactivation fallback and retained choices after reactivation.
Unpublishing removes the public post and its sitemap entry. WebDriver DOM
inspection is test instrumentation, not application-side JavaScript. This suite
passed locally in Edge using registry CLI 0.8.18/runtime 0.9.4; Chrome remains the
existing CI browser. No new Node dependency is introduced.

Both modes also exercise the standalone page editor from draft creation through
the Spark link and publication. The public heading and body remain unchanged,
while sharing metadata and sitemap membership reflect the saved SEO settings.
The featured-image flow uploads via the Media Library and selects through the
post editor. The public image route is unavailable while the post is a draft,
and the library URL remains private. After publication, an anonymous browser
loads the image at the same absolute URL advertised by both sharing image tags.
Removing the featured image clears those tags, restores the summary card and
revokes the old public image URL. These checks verify Legura output, not previews
cached by external platforms.

## Extension points proven so far

- Built-in catalog: activation and details belong to the existing shared catalog.
- Editor contribution: a shared Spark fields component and links from saved
  content editors, not duplicated SEO validation in each action.
- Public presentation: one structured metadata resolver, not raw HTML injection.
- Lifecycle: migration, authority checks, retained settings and backup policy.

These are concrete integration boundaries, not yet a public third-party hook
registry or a stable plugin SDK. Do not generalize them before another plugin
demonstrates the shared contract.

## Next integration gates

1. The Windows and Linux native upgrade gates passed. The local Windows
   rehearsal passed using the checksum-verified published 0.0.10 archive and a
   native 0.0.11 development candidate before homepage SEO. It applied only migration 029, retained
   existing content, media and Bricktory activation, and verified that Spark
   started disabled. A live backup taken after saving post and page SEO settings
   was restored into a separate installation with a new session key. Admin
   forms, public metadata, sitemap inclusion/exclusion and restart were verified;
   the old reader rejected the new backup and the source stayed unchanged.
   Reproduce with `python -B scripts/smoke-schema-upgrade.py PRIOR CANDIDATE --spark-upgrade`
   using fresh, unpacked packages. This is not an operator upgrade or publication.
2. Re-run both platform release gates on the homepage SEO candidate (migrations
   029 and 030 from 0.0.10). Custom social image overrides remain separate work.

No operator installation is changed by these source tests.

Tooling finding: [framework issue #474](https://github.com/vladanPro/axonyx-framework/issues/474)
records a compiled direct `return Native.call(...)` code-generation defect in
CLI 0.8.17. Spark uses the existing `data value = Native.call(...); return value`
pattern. The separate direct-return defect remains open; the XML/routing patches
do not address it.

Social image overrides, canonical overrides, structured data, redirects, keyword
scoring, AI suggestions, search-engine submission and marketplace are later work.
