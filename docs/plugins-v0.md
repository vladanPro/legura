# Built-in plugins V0

This development feature activates bundled code, not uploaded packages.
Bricktory is the first registered tool. Development 0.0.11 adds default-off
[Spark SEO](spark-seo-v0.md) for homepage, post and page search metadata. Sterling is a future shop concept,
not an installed or available plugin.

The administrator list is rendered from a server-side built-in catalog, shared
with mutation identifier validation. The catalog owns each tool's identifier,
title, description and workspace route; activation is read from the database.
The displayed Legura version identifies the containing product build, not a
separately versioned plugin package. Adding a catalog entry alone does not
install a plugin: its code, schema constraints, permissions and tests must also
be explicitly integrated. There is no runtime discovery or uploaded-code loader.

Spark uses migrations 029 and 030 without changing migration 028. Active Administrators
and Editors may save post/page SEO; only Administrators activate Spark and edit
homepage SEO. Disabling
restores baseline public metadata without deleting choices. Spark has a preview
placeholder until a real screenshot is captured. The sitemap/sharing development
slice adds current-state XML delivery and Open Graph/Twitter metadata through
runtime 0.9.4 and CLI 0.8.18, without a new CMS schema. Native release/browser gates remain.

Plugin cards show a real workspace screenshot captured with synthetic content,
an Active/Inactive badge, and a Details link. With scripts, Details opens a
labelled native HTML dialog with browser-managed modal focus, Escape and a
Close button. Without scripts, the same link opens an administrator-only
details route. Editor and Subscriber accounts cannot read that route.
The screenshot is a static preview, not content from the current installation.

Only an active administrator may change activation at /admin/plugins.
Actions use the standard session and CSRF boundary and recheck the administrator
in the database transaction. Unknown plugin identifiers are rejected.

An empty activation table uses the existing LEGURA_BRICKTORY environment
default. The first saved choice takes precedence, including explicit disable.
Navigation, workspace access, and editor mutation guards read current activation.
Disabling does not delete drafts or published layouts, and public rendering stays
available. Re-enabling restores access to saved editor content.

Migration 028 adds settings without seeding or modifying content.
It refuses rollback while stored activation choices exist.
This schema targets the 0.0.10 Pilot 1 candidate. Its backup reader accepts
known producers 0.0.1 through 0.0.10; older readers reject 0.0.10 archives.
Native archive upgrade gates must pass before publication. Never replace the
published 0.0.9 package with a different schema.

## Verification

`cargo test --locked --lib plugins::tests` covers current authority, persisted
activation, live editor guards, retained content and guarded rollback.
`pwsh -File scripts/smoke-auth.ps1 -Plugins -Users` uses a disposable database
and compiled server to prove session/CSRF and role restrictions, enable/disable,
published-page retention and restart persistence. It never uses the local CMS database.

## Upgrade Rehearsal

`python -B scripts/smoke-schema-upgrade.py PRIOR_PACKAGE CANDIDATE_PACKAGE --plugins-upgrade`
starts with a fresh extracted 0.0.9 Pilot 1 package and a 0.0.10 candidate.
It seeds published content, an independent private Bricktory draft and media,
then rehearses the backup migration into new files. Exactly migration 028 must
be pending, and all existing CMS table contents must remain unchanged.
The test verifies environment-flag fallback, persisted choices overriding that
flag after restart, private draft retention and backup/restore of activation.
The source database, media, configuration and pre-upgrade archive are hashed
and must remain unchanged. CI pins both published platform archive checksums.
The published 0.0.9 reader must reject the newly produced archive while still
reading its original backup. Passing a rehearsal does not authorize publication
or switching a real installation; both platform release gates remain required.
