# Built-in plugins V0

This development feature activates bundled code, not uploaded packages.
Bricktory is the first registered tool. Sterling is a future shop concept,
not an installed or available plugin.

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
Do not release this schema as another 0.0.9 package: a future product release
must update backup compatibility and pass native archive upgrade rehearsals.

## Verification

`cargo test --locked --lib plugins::tests` covers current authority, persisted
activation, live editor guards, retained content and guarded rollback.
`pwsh -File scripts/smoke-auth.ps1 -Plugins -Users` uses a disposable database
and compiled server to prove session/CSRF and role restrictions, enable/disable,
published-page retention and restart persistence. It never uses the local CMS database.
