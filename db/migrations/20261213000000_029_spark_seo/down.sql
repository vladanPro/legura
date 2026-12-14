-- Never silently discard SEO choices or a persisted activation decision.
CREATE TABLE _legura_spark_rollback_guard (blocked INTEGER CHECK (blocked = 0));
INSERT INTO _legura_spark_rollback_guard SELECT 1 FROM legura_post_seo LIMIT 1;
INSERT INTO _legura_spark_rollback_guard SELECT 1 FROM legura_page_seo LIMIT 1;
INSERT INTO _legura_spark_rollback_guard SELECT 1 FROM legura_plugins WHERE id='spark' LIMIT 1;
DROP TABLE _legura_spark_rollback_guard;
DROP TABLE legura_post_seo;
DROP TABLE legura_page_seo;
ALTER TABLE legura_plugins RENAME TO _legura_plugins_previous;
CREATE TABLE legura_plugins (
  id TEXT PRIMARY KEY CHECK (id IN ('bricktory')),
  enabled INTEGER NOT NULL CHECK (enabled IN (0, 1))
);
INSERT INTO legura_plugins SELECT id, enabled FROM _legura_plugins_previous;
DROP TABLE _legura_plugins_previous;
