ALTER TABLE legura_plugins RENAME TO _legura_plugins_previous;
CREATE TABLE legura_plugins (
  id TEXT PRIMARY KEY CHECK (id IN ('bricktory', 'spark')),
  enabled INTEGER NOT NULL CHECK (enabled IN (0, 1))
);
INSERT INTO legura_plugins SELECT id, enabled FROM _legura_plugins_previous;
DROP TABLE _legura_plugins_previous;

CREATE TABLE legura_post_seo (
  content_id TEXT PRIMARY KEY NOT NULL REFERENCES legura_posts(id) ON DELETE CASCADE,
  title TEXT NOT NULL DEFAULT '' CHECK (length(title) <= 160 AND instr(title, char(0)) = 0),
  description TEXT NOT NULL DEFAULT '' CHECK (length(description) <= 320 AND instr(description, char(0)) = 0),
  noindex INTEGER NOT NULL DEFAULT 0 CHECK (noindex IN (0, 1))
);
CREATE TABLE legura_page_seo (
  content_id TEXT PRIMARY KEY NOT NULL REFERENCES legura_pages(id) ON DELETE CASCADE,
  title TEXT NOT NULL DEFAULT '' CHECK (length(title) <= 160 AND instr(title, char(0)) = 0),
  description TEXT NOT NULL DEFAULT '' CHECK (length(description) <= 320 AND instr(description, char(0)) = 0),
  noindex INTEGER NOT NULL DEFAULT 0 CHECK (noindex IN (0, 1))
);
