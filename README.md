# Legura CMS

A self-hosted content management system built on Axonyx.

For source formatting, format-on-save and the optional staged-content guard,
see [Source formatting](docs/source-formatting-v1.md).

Legura takes its name from the Serbian word for alloy: distinct elements forming
one useful whole. Content, design, and application behavior belong together,
without forcing the user to learn the framework underneath.

## Status

See [0.0.10 Pilot 1 notes](docs/releases/0.0.10-pilot.1.md) for built-in plugin
activation, previews, details and backup compatibility. Published native downloads
and their availability are listed on [GitHub Releases](https://github.com/vladanPro/legura/releases).
A source version number alone does not indicate that native packages are published.

Legura is a source and native-package pilot with setup, administration, posts,
editor, media and backup/restore flows. The runtime-only package can initialize
a fresh local SQLite installation without Cargo at runtime.
Experimental Windows/Linux downloads are available on
[GitHub Releases](https://github.com/vladanPro/legura/releases);
there is no stable production installer or automatic upgrade path yet.
For account roles, adding/deactivating users and personal password changes, see
[Accounts and personal profiles](docs/accounts-guide.md). The guide explicitly
separates current `dev` behavior from the published Pilot 1 download.
The isolated compiled setup/auth smoke covers setup races, CSRF, sessions and
authorization. The following paragraphs record earlier implementation steps;
current dependency pins live in `Cargo.toml` and `.github/workflows/ci.yml`.

On the development branch, new installations can start with a basic website
or a blank site. The basic website creates an editable About page, a removable
welcome post, a Home, About, and Blog header menu, and a separate About and Blog
footer menu. A blank site starts with an editable Home link. Manage menus and
preview saved public links in **Administration > Navigation**.
Upgrading an installation does not seed or replace its content or menus.

**Appearance > Customize** manages the public site identity, color mode,
palette, and homepage. It previews saved choices and can use a selected Media
image as the public site icon without opening the rest of the library.
See the [0.0.9 pilot notes](docs/releases/0.0.9-pilot.1.md) for upgrade and
rollback guidance.

Pages V0 adds standalone plain-text pages under **Administration > Pages**.
Create a draft, preview the saved content privately, then publish it under
`/pages/` (for example, `/pages/o-nama`). Slugs are fixed after creation. Setting the
page back to Draft hides it from visitors. Pages are separate from blog posts,
and publishing a page does not add it to a menu. The optional [Bricktory
preview](docs/bricktory.md) lets editors save and publish Heading and Text blocks
without replacing the ordinary page body.

**Administration > Language** stores English or Serbian (Latin) independently
for the admin interface and the public content. The language settings screen
is the first translated admin screen. The public preference labels the saved
post and page content with HTML `lang`; it does not translate text or change
the public theme. Other admin screens and public navigation remain English.

### Earlier acceptance milestones

Typed-action-query/expression fixes (#323/#324) were published in core 0.6.4,
runtime 0.6.3 and CLI 0.6.7. Registry-only compiled HTTP acceptance passed on
2026-10-09; no source framework checkout is needed for that test.

Browser acceptance subsequently found lost action redirects and missing CSRF
proof on native validation retries in those published versions. The fixes are
published in core 0.6.5/runtime 0.6.4/CLI 0.6.8. Isolated HTTP and Chromium
JS/no-JS acceptance pass with registry packages on Windows (2026-10-09), without
source overrides. Required Linux registry/browser CI passed and browser PR #2
is integrated into dev.

Posts V0 adds private create/edit, draft/published status, public published pages
and plain-text rendering. Its typed not-found framework fixes are published in
core 0.6.6/runtime 0.6.5/CLI 0.6.9/scaffold 0.6.7 after green release CI.
The development application lockfile uses core `0.9.1` and runtime `0.9.2`;
CI pins CLI `0.8.17` for
public/private images and post authoring, replacing temporary source pins. See
[Private Media HTTP](docs/private-media-http-v0.md) for registry acceptance and
boundaries. The editor remains on its independent locked Git revision.
Acceptance includes HTTP posts and both browser modes alongside auth.
The Posts acceptance/integration gate is recorded in docs/posts-v0.md.

Editor validation adds field-level duplicate-slug feedback and preserves long
allowlisted text during native 422 retries within the 64 KiB request budget.
The runtime fix is published as 0.6.6; core, CLI and UI are unchanged. Concurrent
DB conflicts and oversized requests still have separate recovery limitations.

Post Deletion V1 adds a separate permanent-delete confirmation page, current
administrator checks and slug-confirmed POST mutation. It has no trash or undo.
See [the deletion contract](docs/posts-delete-v1.md) for acceptance and boundaries.

Backup / Restore V1 adds a local Rust maintenance tool for verified SQLite
snapshots and recovery to a new database, never overwriting an existing file.
See [the operator procedure](docs/backup-restore-v1.md). Configuration secrets,
encryption, scheduling and future media backup are outside this first version.
For source-pilot start/stop and wrapper commands that locate the shared Cargo
target automatically, see [Local Operator Quickstart](docs/operator-quickstart.md).
The experimental [Native Package V0](docs/native-package-v0.md) runs an already
initialized compatible installation without source or Cargo at runtime. Native
DB initialization and new local HTTP configuration with random secrets are
available through the native maintenance tool; a
production installer remains a separate gate. See the
[native upgrade rehearsal](docs/native-package-v0.md#operator-rehearsal-backup-to-preflight)
for package verification, backup, and inactive recovery checks.

Setup/login now have keyboard skip navigation, named forms, linked field errors
and small-screen acceptance with and without JavaScript. See the scoped
[accessibility proof](docs/setup-login-accessibility-v1.md); this is not a full
accessibility audit or production certification.

The shared administration frame composes Foundry AppShell and Sidebar for
overview, posts and editor screens. See [the layout contract](docs/admin-shell-v0.md)
and [Light/Dark appearance](docs/appearance-v0.md). These remain development
pilots, not a stable production release.
The [public theme boundary](docs/public-theme-boundary-v0.md) separates the
public home/blog frame from setup/login/admin appearance. An administrator can
select either built-in Default or Editorial at `/admin/appearance`; this changes
the public layout and palette without changing posts or backoffice settings.

At `/admin/language`, Legura stores separate admin and public content language
preferences. The settings screen uses Axonyx message catalogs for English and
Serbian (Latin), with English fallback. Other admin screens remain English.
The public preference sets the language annotation on published posts and pages;
it does not translate their content.

The [posts table contract](docs/posts-table-v1.md) explains published Foundry UI
adoption and why search and pagination remain server-owned.

The [opt-in Media library](docs/product-media-library-v0.md) adds private image
uploads and bounded listing at `/admin/media`, using the existing local storage
foundation. It stays disabled until an operator configures valid private storage.
Private image previews use a session-verified endpoint;
featured-image attachment and the guarded [deletion confirmation](docs/media-deletion-ui-v0.md)
have separate acceptance contracts. Existing installations are not changed by
these source tests.
The [post image foundation](docs/post-image-foundation-v0.md) establishes the
optional featured-image relation and transactional selection rules. The
[private image picker](docs/post-image-picker-v0.md) adds separate image/alt
settings to saved posts.
The [published image read service](docs/published-image-read-v0.md) establishes
the per-post read grant. [Public post images](docs/public-post-images-v0.md)
connect that grant to an anonymous endpoint and the published story, with a
placeholder for unavailable selected images. The media library stays private.
The [private read service](docs/private-media-read-v0.md) validates referenced
images and constructs binary responses in Rust. The [HTTP bridge](docs/private-media-http-v0.md)
rechecks the current administrator and exposes no public filesystem directory.
The [Media availability contract](docs/media-availability-v0.md) supplies a
validated, server-owned boolean for product navigation, not an upload grant.

An isolated protected-upload proof is merged in `dev` (PR #48), after all seven
CI gates passed. Its startup hook (framework PR #357) is published in CLI 0.6.15,
first adopted from crates.io; the current private-image CI uses registry CLI
0.8.17. The
[library view pilot](docs/media-library-view-v0.md) is the basis of the opt-in
product page. Existing operator installations are not automatically activated.

The read-only [media integrity check](docs/media-integrity-check-v0.md) prepares
the backup boundary. Database-only backup refuses media references; coordinated
file-inclusive recovery was still separate at this stage.

An experimental [`.legura` archive container](docs/legura-archive-v0.md) can package
an explicitly supplied frozen snapshot or capture live SQLite through its backup
API, including referenced images. Inactive recovery into a NEW private directory
validates SQLite and exact media references without switching configuration.
An explicit read-only [recovery compatibility check](docs/recovery-compatibility-v0.md)
checks current product migrations, schema, content and original archived bytes.
Operator activation remains separate; a recovery receipt is not startup certification.
An [isolated activation proof](docs/recovery-activation-proof-v0.md) exercises
stop/check/switch/start with new session secrets and source rollback, without
changing the developer's running CMS or claiming an operator activation command.
The [native media configuration](docs/native-media-config-v0.md) now uses Legura's
own startup hook and the application DB settings, disabled by default. Operator
media pages and delivery were still inactive at that stage. The current pilot
source uses registry CLI 0.8.17 and runtime 0.9.2.

The native tool can now generate a NEW [private recovery configuration](docs/recovery-private-config-v0.md)
with independent session/setup secrets after archive compatibility checks. It
never replaces an existing `.env` or activates a service.

## Product

- Own your server, content, files, and database.
- Install and configure through a guided browser setup.
- Write and publish through an approachable administration interface.
- Extend through Axonyx-powered themes and application integrations over time.
- Use native binaries or source builds; Docker is optional.

Legura is an independent product, not a WordPress fork or compatibility layer.
Its [presentation website](https://legura.axonyx.dev/) is separate from the
installed CMS.

## First Milestone

One administrator, secure login/logout, post creation/editing/deletion,
draft/published status, and public published-post pages backed by SQLite.
No page builder, marketplace, or plugin execution platform in this milestone.

See [the roadmap](docs/roadmap.md), [product boundary](docs/product.md), and
[installation model](docs/installation.md).
The [Posts V0 contract](docs/posts-v0.md) records implemented scope and remaining gates.
The [posts listing pilot](docs/posts-listing-v0.md) documents filtering,
pagination, title search and its compiled cargo-axonyx 0.6.12 tooling requirement.
The [administration overview](docs/admin-overview-v0.md) documents database-backed
post counts, filtered-list shortcuts and the first-draft prompt.
The [private saved preview](docs/posts-preview-v0.md) lets an administrator
review a post without publishing it or losing unsaved editor text.

Create/update share pure post validation through `app/domain/posts.ax`.
The [shared validation proof](docs/shared-post-validation-v0.md) records the
published compiler fix and registry-only HTTP/backup acceptance. The editor
package remains pinned to Git; operator activation is separate.

The rich-text proofs now use published CLI 0.6.13, runtime 0.6.9 and
UI 0.0.86 without source overrides. See [post editor acceptance](docs/post-editor-forms-v0.md).
This is not editor publication or activation in the operator installation.

Public published-post rendering now validates stored content through Rust before
passing fixed rich markup into ASX. See [the rendering boundary](docs/public-richtext-rendering-v0.md).
Private saved preview uses the same validated rich renderer under administrator
guards. [Active form integration](docs/active-editor-v0.md) connects the real
create/edit forms; applying it to an existing operator installation remains a
separate, backup-first step.

Isolated editor loaders also revalidate stored documents on the server before
mounting them, without repairing or rewriting the database. See
[the editor read boundary](docs/editor-storage-validation-v0.md).

Build tooling can export the pinned editor's embedded ASX/CSS/JS bundle to a new
directory with a hash inventory. See [package assets](docs/editor-package-assets-v0.md).
Source prepare/build installs and verifies the pinned generation; it does not
upgrade an existing operator checkout automatically.

The [side-by-side installation helper](docs/editor-managed-install-v0.md) installs
content-addressed editor generations and refuses local changes. Activation stays
explicit; there is no overwrite or automatic cleanup of old generations.

Before activation, [content-check](docs/editor-content-check-v0.md) can audit a
specified SQLite database read-only and report content compatibility counts,
without printing post content or repairing rows.

The [setup/auth pilot](docs/setup-auth-v0.md) documents local initialization and
the acceptance gate. HTTP acceptance is not a security audit or production
readiness proof. Do not deploy this development pilot publicly.

## Development

The [rich-text storage contract](docs/richtext-storage-v0.md) now backs real CMS
forms through the pinned editor package and native Rust validation. New posts
default to rich text, with explicit plain-text creation at `/admin/posts/new/plain`.
Existing plain posts retain their format; rich editing requires JavaScript.
No public CMS release, automatic conversion or operator upgrade is implied.

For a local SQLite trial, follow the [tested source preparation](docs/installation.md#local-sqlite-pilot).
`pwsh -File scripts/local.ps1 -Task prepare` initializes/checks/builds;
`pwsh -File scripts/local.ps1 -Task start` serves the setup screen on localhost.
This is a development pilot, not a production installer or prebuilt release.

Feature branches target `dev`. Completed releases move from `dev` to `main`
through a pull request. Only documented, tested behavior should be described as
available. Package names and commands in planning documents are not implemented.

Pull requests to development branches run formatting and Rust tests on Linux
and Windows. Pull requests to `main` also run the full browser, native content,
and packaging suites. A push to `main` runs only the compiled HTTP smoke on
the landed commit. Use the workflow's manual trigger for a full run on demand.
The required GitHub check is still named `Registry Compiled Auth`; it now
reports whether all jobs required for that event passed.

License selection remains pending; public visibility alone is not a license.
