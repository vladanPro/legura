# Spark SEO V0

Spark is Legura's first-party SEO plugin, developed in bounded steps. It is not
an integration with Yoast, and does not promise search rankings or a score.

## Foundation (this change)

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

## Next integration gates

1. Add versioned storage for overrides and expand the built-in plugin identifier
   constraint without rewriting migration 028. Preserve choices when disabled.
   Update backup compatibility and inactive upgrade rehearsals before release.
2. Add guarded native save/load services and an SEO panel on saved posts/pages.
   Use existing active-admin/editor authority, sessions, CSRF and native forms.
   Publish/noindex choices are not access control: drafts stay private regardless.
3. Connect one escaped head metadata boundary and a public sitemap endpoint.
   Exclude stored noindex content from the sitemap at the SQL read boundary.
   Disabled Spark must restore existing baseline metadata, not duplicate tags.
4. Add Open Graph title/description/canonical fallback. Reuse only the existing
   public image authorization boundary; never expose private media-library URLs.
5. Prove enable/disable, retained settings, restart, draft/unpublish/trash,
   escaping, JS/no-JS forms and backup/recovery through compiled HTTP acceptance.

Until these gates pass, Spark is not in the activatable catalog, there is no
editor UI or sitemap HTTP route, and no operator installation is changed.
Social image overrides, canonical overrides, structured data, redirects, keyword
scoring, AI suggestions, search-engine submission and marketplace are later work.
