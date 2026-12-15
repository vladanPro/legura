-- Switch to an older theme before downgrading; the insert rejects Dinamik.
CREATE TABLE legura_public_theme_previous (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  theme TEXT NOT NULL CHECK (theme IN ('default', 'editorial', 'legura')),
  color_mode TEXT NOT NULL DEFAULT 'light' CHECK (color_mode IN ('light', 'dark')),
  palette TEXT NOT NULL DEFAULT 'theme' CHECK (palette IN ('theme', 'silver', 'bronze', 'gold'))
);
ALTER TABLE legura_public_theme_previous ADD COLUMN homepage_page_id TEXT REFERENCES legura_pages(id) ON DELETE SET NULL;
INSERT INTO legura_public_theme_previous (id, theme, color_mode, palette, homepage_page_id)
  SELECT id, theme, color_mode, palette, homepage_page_id FROM legura_public_theme;
DROP TABLE legura_public_theme;
ALTER TABLE legura_public_theme_previous RENAME TO legura_public_theme;
