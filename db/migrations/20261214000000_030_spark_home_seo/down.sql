-- Refuse to discard saved homepage SEO overrides.
CREATE TABLE _legura_home_seo_rollback_guard (blocked INTEGER CHECK (blocked = 0));
INSERT INTO _legura_home_seo_rollback_guard SELECT 1 FROM legura_home_seo WHERE title <> '' OR description <> '';
DROP TABLE _legura_home_seo_rollback_guard;
DROP TABLE legura_home_seo;
