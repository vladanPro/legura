CREATE TABLE _legura_plugins_rollback_guard (blocked INTEGER CHECK (blocked = 0));
INSERT INTO _legura_plugins_rollback_guard SELECT 1 FROM legura_plugins LIMIT 1;
DROP TABLE _legura_plugins_rollback_guard;
DROP TABLE legura_plugins;
