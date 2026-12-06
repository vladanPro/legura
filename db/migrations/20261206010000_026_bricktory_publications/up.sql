CREATE TABLE legura_bricktory_publications (
  page_id TEXT PRIMARY KEY NOT NULL REFERENCES legura_pages(id) ON DELETE CASCADE,
  document TEXT NOT NULL CHECK (length(CAST(document AS BLOB)) BETWEEN 1 AND 12000)
);
