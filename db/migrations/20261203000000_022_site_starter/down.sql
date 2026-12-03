CREATE TABLE _legura_menu_routes_rollback_guard (empty INTEGER NOT NULL CHECK (empty = 1));
INSERT INTO _legura_menu_routes_rollback_guard SELECT NOT EXISTS (SELECT 1 FROM legura_menu_routes);
DROP TABLE _legura_menu_routes_rollback_guard;

DROP TRIGGER legura_seed_basic_site;
DROP VIEW legura_navigation_entries;
DROP TABLE legura_menu_routes;
ALTER TABLE legura_installation DROP COLUMN starter;
