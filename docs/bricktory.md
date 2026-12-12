# Bricktory workspace preview

Bricktory is an experimental, built-in entry point for a future visual Pages
editor. It is off by default. Administrators can enable or disable it at
`/admin/plugins` without rebuilding or restarting the server. Until the first
saved choice, `LEGURA_BRICKTORY=1` supplies the initial enabled state.
The saved database choice overrides that environment default. The link appears
in the shared admin navigation for content managers. The route requires the existing
content-management permission; when disabled, an authorized visitor cannot
open the workspace.

The top-level workspace is a sandbox: reloading clears it. To persist a draft,
open **Edit with Bricktory** next to an existing page in Pages. The editor needs
JavaScript. It saves a private versioned block document, separate from the page
body, with a maximum of 20 Heading/Text blocks and 12 KB per document.

Alternatively, use **New page with Bricktory** and provide a title and slug.
The normal Pages record starts unpublished and opens in the Bricktory editor
without requiring a plain-text body. The regular editor still requires real
plain-text content before it can publish that page.

Saving does not publish or change the page. Use **Publish layout** to publish
the saved blocks on the existing URL, including the homepage if it is assigned
to this page. Later edits do not change the published copy until published
again. The ordinary body is never overwritten. Moving a page to Trash or
setting its status to Draft hides both public views.

Unsaved changes are lost on reload; the last accepted draft save wins. Publishing
rejects an outdated editor view rather than publishing another editor's changes.
Permanent page deletion removes its draft and published snapshot. Migrations 025
and 026 refuse rollback rather than dropping existing layout content. Disabling
the workspace hides editing but does not stop rendering published layouts.
