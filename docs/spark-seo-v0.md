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

The internal sitemap builder excludes stored noindex entries only while Spark
is active. There is still no public sitemap HTTP route. Homepage-specific SEO,
social metadata and image overrides are not included in this settings slice.

Verification commands:

```sh
cargo test --locked --lib
cargo clippy --locked --lib -- -D warnings
pwsh -File scripts/smoke-auth.ps1 -Plugins -Users -Posts -Theme -BackupRestore -ToolPath PATH_TO_CLI_0_8_17
```

Library tests cover authority, activation changes, target lookup, validation,
deletion cascades, retained choices, SQLite backup/reopen, public metadata and
loss-refusing rollback. The compiled HTTP smoke exercises native settings forms,
CSRF rejection, escaped head output, native 422 retention, disable/re-enable and
restart. It runs against disposable databases, not the operator installation.
Passing source tests does not substitute for both native archive upgrade gates.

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

1. Add the public sitemap endpoint with explicit XML content type and tests.
2. Add Open Graph title/description/canonical fallback. Reuse only the existing
   public image authorization boundary; never expose private media-library URLs.
3. Extend browser JS/no-JS and cross-version native archive acceptance, including
   actual upgrade from published 0.0.10 and backup/recovery of saved Spark settings.

No operator installation is changed by these source tests.

Tooling finding: [framework issue #474](https://github.com/vladanPro/axonyx-framework/issues/474)
records a compiled direct `return Native.call(...)` code-generation defect in
CLI 0.8.17. Spark uses the existing `data value = Native.call(...); return value`
pattern. This is not a framework fix or a new published toolchain version.

Social image overrides, canonical overrides, structured data, redirects, keyword
scoring, AI suggestions, search-engine submission and marketplace are later work.
