CREATE TABLE _legura_bricktory_rollback_guard (blocked INTEGER CHECK (blocked = 0));
INSERT INTO _legura_bricktory_rollback_guard SELECT count(*) FROM legura_bricktory_drafts;
DROP TABLE _legura_bricktory_rollback_guard;
DROP TABLE legura_bricktory_drafts;
