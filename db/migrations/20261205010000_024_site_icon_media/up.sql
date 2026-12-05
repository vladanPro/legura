ALTER TABLE legura_general_settings ADD COLUMN site_icon_media_id TEXT REFERENCES legura_media(id) ON DELETE SET NULL;
