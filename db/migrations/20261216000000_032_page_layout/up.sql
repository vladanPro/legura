ALTER TABLE legura_pages ADD COLUMN layout_id TEXT NOT NULL DEFAULT 'inherit' CHECK (layout_id IN ('inherit', 'standard', 'wide'));
