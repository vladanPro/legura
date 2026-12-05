ALTER TABLE legura_public_theme ADD COLUMN homepage_page_id TEXT REFERENCES legura_pages(id) ON DELETE SET NULL;
