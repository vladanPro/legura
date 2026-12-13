CREATE TABLE legura_home_seo (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  title TEXT NOT NULL DEFAULT '' CHECK (length(title) <= 160 AND instr(title, char(0)) = 0),
  description TEXT NOT NULL DEFAULT '' CHECK (length(description) <= 320 AND instr(description, char(0)) = 0)
);
