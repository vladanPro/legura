# Bricktory workspace preview

Bricktory is an experimental, built-in entry point for a future visual Pages
editor. It is off by default. Set the server process environment variable
`LEGURA_BRICKTORY=1` and restart the compiled server to reveal its link on the
Dashboard and in Pages. The route requires the existing content-management
permission; when disabled, an authorized visitor cannot open the workspace.

The workspace can add, edit, reorder and remove Heading and Text blocks in a
live preview. It requires JavaScript and keeps its state in memory: leaving or
reloading clears the preview. It does not change Pages, Posts, or public
rendering. The next slice is persistent drafts attached to existing Pages;
the public renderer must remain independent of the editing workspace.
