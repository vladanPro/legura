# Bricktory workspace preview

Bricktory is an experimental, built-in entry point for a future visual Pages
editor. It is off by default. Set the server process environment variable
`LEGURA_BRICKTORY=1` and restart the compiled server to reveal its link in the
shared admin navigation for content managers. The route requires the existing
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

Saving does not publish or change the page. Unsaved changes are lost on reload,
and the last accepted save wins. Trashed pages cannot be edited; restoring a
page restores access to its draft. Permanent page deletion removes the draft.
Migration 025 rejects rollback while draft rows exist. Disabling the workspace
hides editing but does not remove any saved drafts.
