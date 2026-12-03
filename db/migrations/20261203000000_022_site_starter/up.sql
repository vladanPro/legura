ALTER TABLE legura_installation ADD COLUMN starter TEXT NOT NULL DEFAULT 'blank' CHECK (starter IN ('blank', 'basic'));

CREATE TABLE legura_menu_routes (
  menu_id TEXT NOT NULL REFERENCES legura_menus(id) ON DELETE CASCADE,
  target TEXT NOT NULL CHECK (target IN ('home', 'blog')),
  position INTEGER NOT NULL CHECK (position BETWEEN 1 AND 10000),
  visible INTEGER NOT NULL DEFAULT 1 CHECK (visible IN (0, 1)),
  PRIMARY KEY (menu_id, target)
);

CREATE VIEW legura_navigation_entries AS
  SELECT item.menu_id, item.page_id AS entry_id, 'page' AS kind, page.title, page.status,
         '/pages/' || page.slug AS href, item.position, item.visible
  FROM legura_menu_items item JOIN legura_pages page ON page.id = item.page_id
  UNION ALL
  SELECT menu_id, target, 'route', CASE target WHEN 'home' THEN 'Home' ELSE 'Blog' END, 'published',
         CASE target WHEN 'home' THEN '/' ELSE '/posts' END, position, visible
  FROM legura_menu_routes;

-- Stable IDs are scoped to the single installation in this database.
CREATE TRIGGER legura_seed_basic_site AFTER INSERT ON legura_installation
WHEN NEW.starter = 'basic'
BEGIN
  INSERT INTO legura_posts (id, title, slug, body, status, created_by) VALUES (
    '00000000-0000-4000-8000-000000000003', 'Hello world!', 'hello-world',
    'Welcome to Legura! This is your first post. Edit it to share your own story, or remove it and start fresh.',
    'published', NEW.admin_id
  );
  INSERT INTO legura_pages (id, title, slug, body, status) VALUES (
    '00000000-0000-4000-8000-000000000001', 'About', 'about',
    'Welcome! This is the About page. Edit it to tell visitors who you are and what this site is about.', 'published'
  );
  INSERT INTO legura_menus (id, name) VALUES
    ('00000000-0000-4000-8000-000000000002', 'Main menu'),
    ('00000000-0000-4000-8000-000000000004', 'Footer menu');
  INSERT INTO legura_menu_items (menu_id, page_id, position) VALUES
    ('00000000-0000-4000-8000-000000000002', '00000000-0000-4000-8000-000000000001', 20),
    ('00000000-0000-4000-8000-000000000004', '00000000-0000-4000-8000-000000000001', 10);
  INSERT INTO legura_menu_routes (menu_id, target, position) VALUES
    ('00000000-0000-4000-8000-000000000002', 'home', 10),
    ('00000000-0000-4000-8000-000000000002', 'blog', 30),
    ('00000000-0000-4000-8000-000000000004', 'blog', 20);
  UPDATE legura_menu_locations SET menu_id = '00000000-0000-4000-8000-000000000002' WHERE location = 'header';
  UPDATE legura_menu_locations SET menu_id = '00000000-0000-4000-8000-000000000004' WHERE location = 'footer';
END;
