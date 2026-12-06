# Bricktory workspace preview

Bricktory is an experimental, built-in entry point for a future visual Pages
editor. It is off by default. Set the server process environment variable
`LEGURA_BRICKTORY=1` and restart the compiled server to reveal its link on the
Dashboard and in Pages. The route requires the existing content-management
permission; when disabled, an authorized visitor cannot open the workspace.

The preview does not edit or publish content, install external plugins, or
change storage. It does not alter Pages, Posts, or public rendering. The next
slice is a draft-only Pages editor with typed blocks and a preview; the public
renderer must remain independent of whether the editing workspace is enabled.
