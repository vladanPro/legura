CREATE TABLE legura_plugins (
  id TEXT PRIMARY KEY CHECK (id IN ('bricktory')),
  enabled INTEGER NOT NULL CHECK (enabled IN (0, 1))
);
