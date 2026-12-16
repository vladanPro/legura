-- Older builds cannot preserve a page's explicit layout selection.
CREATE TEMP TABLE legura_page_layout_downgrade (overrides INTEGER NOT NULL CHECK (overrides = 0));
INSERT INTO legura_page_layout_downgrade
  SELECT COUNT(*) FROM legura_pages WHERE layout_id <> 'inherit';
DROP TABLE legura_page_layout_downgrade;
ALTER TABLE legura_pages DROP COLUMN layout_id;
