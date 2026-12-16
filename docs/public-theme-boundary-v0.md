# Public Theme Boundary V0

Legura is one Axonyx application with separate presentation surfaces. The
public home page and `/posts` subtree render inside `PublicFrame`; setup,
login and `/admin` render inside `BackofficeFrame`. Both frames share the root
head/assets, database and route graph, but own separate Foundry boundaries.

The public frame ships with **Classic** (Silver, centered reading layout),
**Alloy** (Bronze, wider editorial layout) and **Legura** (Bronze, paper
surfaces in Light mode, serif headings, and public navigation). Classic and
Alloy keep the historical `default` and `editorial` IDs. The selected theme is stored in the
singleton `legura_public_theme` database row. An administrator selects it at
`/admin/appearance` using **Activate**; the choice takes effect on the next
public request and survives a restart. Explicit public mode and palette
settings stay in place. Manage those settings and the homepage under
**Appearance → Customize**. The homepage can show the latest post or a chosen
published page. Drafted, trashed, or deleted pages are never rendered at the
homepage, which falls back to the latest post. Before downgrading to a release without Legura,
activate Classic or Alloy; the downgrade rejects an active Legura bundle.
Manage the public site title, tagline and site icon in Customize as well.
The site icon is used in the public frame and its browser tab; the administration
keeps the Legura icon.
**Choose site icon from Media** makes only the selected library image available
as the public icon. Replacing or clearing that selection revokes the old icon
URL without deleting the file. If the selected image is deleted from Media,
Legura uses the configured fallback path or its built-in icon.
Site addresses and the administration email stay in Settings. The Customize
preview shows saved settings; use **View public site** to see the full page.
The backoffice keeps its Silver + Classic frame and
its independent Light/Dark preference. The appearance script and picker target
only `.legura-app`, never `.legura-public`. A saved backoffice Dark preference
must not change the public frame, even in the same browser session.

**Dinamik Plus** is a built-in showroom theme, selectable under Appearance.
The branded landing appears on the default homepage; selecting a published
page in Customize takes precedence. Menus, editable site identity, blog and
published pages remain Legura-owned. Product links go to the existing external
WooCommerce shop and the demonstration photos reference its public media.
There is no product sync, cart, checkout or Sterling dependency. Switch to
another built-in theme before downgrading to a version without Dinamik.

### Page Layout V1

For a CMS Page, the public renderer resolves an available per-page layout,
then the active theme default, then Legura Standard. The same rule applies to
a Page assigned as the homepage and its own public URL. New and existing
pages inherit by default. Dinamik defaults to Wide; Dinamik and Alloy allow
explicit Wide. If a theme cannot use a saved layout, activation does not erase
that choice. Switching to a compatible theme restores it.

**Page presentation** in the editor shows the effective layout, its source,
and which editor provides the current public content. Saving a layout changes
presentation immediately for an already published page. It does not publish
a draft, convert content, or change a published Bricktory document. **Edit
with** opens the other editor; it does not publish or change content ownership.
There is no uploaded-theme runner or Sterling integration.

This is one operator-facing theme choice that bundles layout and Foundry
tokens, not merely a palette switch. It is not a theme installer: there is no
upload, marketplace, arbitrary CSS execution or public theme switcher. Public
not-found and error pages use the safe default public frame rather than loading
the database from an error boundary. The global fallbacks still use the stable
backoffice frame. Future installable themes must preserve posts, authentication,
admin actions and their data contracts.

The isolated compiled `-Theme` HTTP proof covers authorization, CSRF,
allowlisted selection, public render, restart persistence and restoration.
The isolated compiled posts HTTP proof still covers create/edit/publish,
private drafts, deletion and restart. Chromium posts/browser and auth/browser
proofs run with JavaScript enabled and disabled. The posts browser also asserts
the public boundary on `/` and `/posts`, checks it has no backoffice controls,
then switches admin Dark in the same browser context and verifies public Light
is unchanged. An unpublished story must return a branded public 404 without
backoffice controls. This is not an operator theme-selection or visual-design audit.
