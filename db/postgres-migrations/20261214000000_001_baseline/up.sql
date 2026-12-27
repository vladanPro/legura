-- Fresh PostgreSQL installs only. The SQLite migration history stays separate.
CREATE TABLE legura_users (
  id text PRIMARY KEY,
  email text NOT NULL,
  role text NOT NULL CHECK (role IN ('admin', 'editor', 'subscriber')),
  status text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'inactive')),
  session_generation text NOT NULL DEFAULT ''
);
CREATE UNIQUE INDEX legura_users_email_idx ON legura_users (lower(email));

CREATE TABLE legura_credentials (
  user_id text PRIMARY KEY REFERENCES legura_users(id),
  email text NOT NULL,
  password_hash text NOT NULL
);
CREATE UNIQUE INDEX legura_credentials_email_idx ON legura_credentials (lower(email));

CREATE TABLE legura_installation (
  id integer PRIMARY KEY CHECK (id = 1),
  site_name text NOT NULL,
  admin_id text NOT NULL REFERENCES legura_users(id),
  starter text NOT NULL DEFAULT 'blank' CHECK (starter IN ('blank', 'basic'))
);

CREATE TABLE legura_posts (
  id text PRIMARY KEY,
  title text NOT NULL CHECK (length(trim(title)) BETWEEN 1 AND 160),
  slug text NOT NULL UNIQUE CHECK (length(slug) BETWEEN 1 AND 120 AND slug COLLATE "C" ~ '^[a-z0-9]([a-z0-9-]*[a-z0-9])?$'),
  body text NOT NULL CHECK (length(trim(body)) BETWEEN 1 AND 20000),
  status text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'published')),
  content_format text NOT NULL DEFAULT 'plain-text' CHECK (content_format IN ('plain-text', 'legura-richtext')),
  content_document text CHECK (
    (content_format = 'plain-text' AND content_document IS NULL)
    OR (content_format = 'legura-richtext' AND content_document IS NOT NULL AND octet_length(content_document) BETWEEN 1 AND 32768)
  ),
  trashed integer NOT NULL DEFAULT 0 CHECK (trashed IN (0, 1) AND (trashed = 0 OR status = 'draft')),
  created_by text REFERENCES legura_users(id),
  created_at text
);

CREATE TABLE legura_pages (
  id text PRIMARY KEY,
  title text NOT NULL CHECK (length(title) BETWEEN 1 AND 160),
  slug text NOT NULL UNIQUE CHECK (length(slug) BETWEEN 1 AND 120),
  body text NOT NULL CHECK (length(body) BETWEEN 1 AND 20000),
  status text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'published')),
  trashed integer NOT NULL DEFAULT 0 CHECK (trashed IN (0, 1) AND (trashed = 0 OR status = 'draft'))
);

CREATE TABLE legura_media (
  id text PRIMARY KEY CHECK (id COLLATE "C" ~ '^[0-9a-f]{64}$'),
  store_id text NOT NULL CHECK (store_id COLLATE "C" ~ '^[a-z0-9-]{1,64}$'),
  content_type text NOT NULL CHECK (content_type IN ('image/jpeg', 'image/png')),
  byte_size integer NOT NULL CHECK (byte_size BETWEEN 1 AND 8388608),
  width integer NOT NULL CHECK (width BETWEEN 1 AND 8192),
  height integer NOT NULL CHECK (height BETWEEN 1 AND 8192 AND width::bigint * height <= 16000000),
  sha256 text NOT NULL CHECK (sha256 COLLATE "C" ~ '^[0-9a-f]{64}$')
);

CREATE TABLE legura_media_cleanup (
  id text PRIMARY KEY CHECK (id COLLATE "C" ~ '^[0-9a-f]{64}$'),
  store_id text NOT NULL CHECK (store_id COLLATE "C" ~ '^[a-z0-9-]{1,64}$'),
  created_at bigint NOT NULL DEFAULT (floor(extract(epoch FROM CURRENT_TIMESTAMP)))
);

CREATE TABLE legura_post_images (
  post_id text PRIMARY KEY REFERENCES legura_posts(id) ON DELETE CASCADE,
  media_id text NOT NULL REFERENCES legura_media(id) ON DELETE RESTRICT,
  alt text NOT NULL CHECK (length(alt) <= 300)
);
CREATE INDEX legura_post_images_media_idx ON legura_post_images(media_id);

CREATE TABLE legura_public_theme (
  id integer PRIMARY KEY CHECK (id = 1),
  theme text NOT NULL CHECK (theme IN ('default', 'editorial', 'legura')),
  color_mode text NOT NULL DEFAULT 'light' CHECK (color_mode IN ('light', 'dark')),
  palette text NOT NULL DEFAULT 'theme' CHECK (palette IN ('theme', 'silver', 'bronze', 'gold')),
  homepage_page_id text REFERENCES legura_pages(id) ON DELETE SET NULL
);
INSERT INTO legura_public_theme (id, theme) VALUES (1, 'default');

CREATE TABLE legura_languages (
  id integer PRIMARY KEY CHECK (id = 1),
  admin_language text NOT NULL CHECK (admin_language IN ('en', 'sr-Latn')),
  site_language text NOT NULL CHECK (site_language IN ('en', 'sr-Latn')),
  interface_language text NOT NULL DEFAULT 'en' CHECK (interface_language IN ('en', 'fr')),
  interface_switcher integer NOT NULL DEFAULT 0 CHECK (interface_switcher IN (0, 1))
);
INSERT INTO legura_languages (id, admin_language, site_language) VALUES (1, 'en', 'en');

CREATE TABLE legura_general_settings (
  id integer PRIMARY KEY CHECK (id = 1),
  tagline text NOT NULL DEFAULT '' CHECK (length(tagline) <= 160),
  site_icon text NOT NULL DEFAULT '',
  legura_url text NOT NULL DEFAULT '',
  site_address text NOT NULL DEFAULT '',
  admin_email text NOT NULL DEFAULT '',
  timezone text NOT NULL DEFAULT 'UTC',
  date_format text NOT NULL DEFAULT 'yyyy-mm-dd' CHECK (date_format IN ('yyyy-mm-dd', 'dd/mm/yyyy', 'mm/dd/yyyy')),
  time_format text NOT NULL DEFAULT '24h' CHECK (time_format IN ('24h', '12h')),
  week_start integer NOT NULL DEFAULT 1 CHECK (week_start BETWEEN 0 AND 6),
  site_icon_media_id text REFERENCES legura_media(id) ON DELETE SET NULL
);
INSERT INTO legura_general_settings (id) VALUES (1);

CREATE TABLE legura_menus (
  id text PRIMARY KEY,
  name text NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 80)
);
CREATE UNIQUE INDEX legura_menus_name_idx ON legura_menus (lower(name));

CREATE TABLE legura_menu_items (
  menu_id text NOT NULL REFERENCES legura_menus(id) ON DELETE CASCADE,
  page_id text NOT NULL REFERENCES legura_pages(id) ON DELETE CASCADE,
  position integer NOT NULL CHECK (position BETWEEN 1 AND 10000),
  visible integer NOT NULL DEFAULT 1 CHECK (visible IN (0, 1)),
  PRIMARY KEY (menu_id, page_id)
);

CREATE TABLE legura_menu_routes (
  menu_id text NOT NULL REFERENCES legura_menus(id) ON DELETE CASCADE,
  target text NOT NULL CHECK (target IN ('home', 'blog')),
  position integer NOT NULL CHECK (position BETWEEN 1 AND 10000),
  visible integer NOT NULL DEFAULT 1 CHECK (visible IN (0, 1)),
  PRIMARY KEY (menu_id, target)
);

CREATE TABLE legura_menu_locations (
  location text PRIMARY KEY CHECK (location IN ('header', 'footer')),
  menu_id text REFERENCES legura_menus(id) ON DELETE SET NULL
);
INSERT INTO legura_menu_locations (location) VALUES ('header'), ('footer');

CREATE VIEW legura_navigation_entries AS
  SELECT item.menu_id, item.page_id AS entry_id, 'page' AS kind, page.title, page.status,
         '/pages/' || page.slug AS href, item.position, item.visible
  FROM legura_menu_items item JOIN legura_pages page ON page.id = item.page_id
  UNION ALL
  SELECT menu_id, target, 'route', CASE target WHEN 'home' THEN 'Home' ELSE 'Blog' END, 'published',
         CASE target WHEN 'home' THEN '/' ELSE '/posts' END, position, visible
  FROM legura_menu_routes;

CREATE TABLE ax_sessions (
  id text PRIMARY KEY,
  subject text NOT NULL,
  data_json jsonb NOT NULL,
  created_at_unix bigint NOT NULL,
  last_seen_at_unix bigint NOT NULL,
  expires_at_unix bigint NOT NULL
);
CREATE INDEX ax_sessions_expires_at_idx ON ax_sessions(expires_at_unix);

CREATE TABLE legura_categories (
  id text PRIMARY KEY CHECK (length(id) BETWEEN 1 AND 128),
  name text NOT NULL CHECK (length(name) BETWEEN 1 AND 80 AND name = trim(name) AND strpos(name, chr(10)) = 0 AND strpos(name, chr(13)) = 0),
  slug text NOT NULL UNIQUE CHECK (length(slug) BETWEEN 1 AND 120 AND slug COLLATE "C" ~ '^[a-z0-9]([a-z0-9-]*[a-z0-9])?$')
);

CREATE TABLE legura_post_categories (
  post_id text NOT NULL REFERENCES legura_posts(id) ON DELETE CASCADE,
  category_id text NOT NULL REFERENCES legura_categories(id) ON DELETE CASCADE,
  PRIMARY KEY (post_id, category_id)
);
CREATE INDEX legura_post_categories_category_idx ON legura_post_categories(category_id, post_id);

CREATE TABLE legura_bricktory_drafts (
  page_id text PRIMARY KEY REFERENCES legura_pages(id) ON DELETE CASCADE,
  document text NOT NULL CHECK (octet_length(document) BETWEEN 1 AND 12000)
);
CREATE TABLE legura_bricktory_publications (
  page_id text PRIMARY KEY REFERENCES legura_pages(id) ON DELETE CASCADE,
  document text NOT NULL CHECK (octet_length(document) BETWEEN 1 AND 12000)
);

CREATE TABLE legura_plugins (
  id text PRIMARY KEY CHECK (id IN ('bricktory', 'spark')),
  enabled integer NOT NULL CHECK (enabled IN (0, 1))
);
CREATE TABLE legura_post_seo (
  content_id text PRIMARY KEY REFERENCES legura_posts(id) ON DELETE CASCADE,
  title text NOT NULL DEFAULT '' CHECK (length(title) <= 160),
  description text NOT NULL DEFAULT '' CHECK (length(description) <= 320),
  noindex integer NOT NULL DEFAULT 0 CHECK (noindex IN (0, 1))
);
CREATE TABLE legura_page_seo (
  content_id text PRIMARY KEY REFERENCES legura_pages(id) ON DELETE CASCADE,
  title text NOT NULL DEFAULT '' CHECK (length(title) <= 160),
  description text NOT NULL DEFAULT '' CHECK (length(description) <= 320),
  noindex integer NOT NULL DEFAULT 0 CHECK (noindex IN (0, 1))
);
CREATE TABLE legura_home_seo (
  id integer PRIMARY KEY CHECK (id = 1),
  title text NOT NULL DEFAULT '' CHECK (length(title) <= 160),
  description text NOT NULL DEFAULT '' CHECK (length(description) <= 320)
);

CREATE FUNCTION legura_guard_owner() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF EXISTS (SELECT 1 FROM legura_installation WHERE admin_id = OLD.id) THEN
    IF TG_OP = 'DELETE' THEN
      RAISE EXCEPTION 'installation owner cannot be deleted' USING ERRCODE = '23514';
    ELSIF NEW.id <> OLD.id OR NEW.role <> 'admin' THEN
      RAISE EXCEPTION 'installation owner must remain an administrator' USING ERRCODE = '23514';
    END IF;
  END IF;
  IF TG_OP = 'DELETE' THEN RETURN OLD; END IF;
  RETURN NEW;
END;
$$;
CREATE TRIGGER legura_owner_keep_admin BEFORE UPDATE OF id, role ON legura_users
  FOR EACH ROW EXECUTE FUNCTION legura_guard_owner();
CREATE TRIGGER legura_owner_keep_account BEFORE DELETE ON legura_users
  FOR EACH ROW EXECUTE FUNCTION legura_guard_owner();

CREATE FUNCTION legura_guard_account_status() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.role = 'admin' OR NEW.role = 'admin' OR NEW.session_generation = ''
     OR NEW.session_generation = OLD.session_generation
     OR EXISTS (SELECT 1 FROM legura_installation WHERE admin_id = OLD.id) THEN
    RAISE EXCEPTION 'account status transition is not permitted' USING ERRCODE = '23514';
  END IF;
  RETURN NEW;
END;
$$;
CREATE TRIGGER legura_account_status_guard BEFORE UPDATE OF status, session_generation ON legura_users
  FOR EACH ROW WHEN (NEW.status <> OLD.status) EXECUTE FUNCTION legura_guard_account_status();

CREATE FUNCTION legura_revoke_sessions() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  DELETE FROM ax_sessions WHERE subject = OLD.id;
  RETURN NEW;
END;
$$;
CREATE TRIGGER legura_account_status_revoke_sessions AFTER UPDATE OF session_generation ON legura_users
  FOR EACH ROW WHEN (NEW.session_generation <> OLD.session_generation) EXECUTE FUNCTION legura_revoke_sessions();

CREATE FUNCTION legura_guard_session() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  -- Serialize against an account update, including changes to non-key columns.
  PERFORM 1 FROM legura_users WHERE id = NEW.subject AND status = 'active'
    AND session_generation = COALESCE(NEW.data_json->>'legura_generation', '') FOR SHARE;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'session is no longer eligible' USING ERRCODE = '23514';
  END IF;
  RETURN NEW;
END;
$$;
CREATE TRIGGER legura_account_session_guard BEFORE INSERT ON ax_sessions
  FOR EACH ROW EXECUTE FUNCTION legura_guard_session();

CREATE FUNCTION legura_guard_media_key() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF EXISTS (SELECT 1 FROM legura_media_cleanup WHERE id = NEW.id) THEN
    RAISE EXCEPTION 'Media cleanup is pending for this key' USING ERRCODE = '23514';
  END IF;
  RETURN NEW;
END;
$$;
CREATE TRIGGER legura_media_cleanup_no_key_reuse BEFORE INSERT ON legura_media
  FOR EACH ROW EXECUTE FUNCTION legura_guard_media_key();

CREATE FUNCTION legura_stamp_post_creation() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  NEW.created_at := to_char(statement_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"');
  RETURN NEW;
END;
$$;
CREATE TRIGGER legura_posts_record_creation BEFORE INSERT ON legura_posts
  FOR EACH ROW WHEN (NEW.created_by IS NOT NULL AND NEW.created_at IS NULL)
  EXECUTE FUNCTION legura_stamp_post_creation();

CREATE FUNCTION legura_seed_site() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  about_id constant text := '00000000-0000-4000-8000-000000000001';
  header_id constant text := '00000000-0000-4000-8000-000000000002';
  footer_id constant text := '00000000-0000-4000-8000-000000000004';
BEGIN
  IF NEW.starter = 'blank' AND EXISTS (
    SELECT 1 FROM legura_menu_locations WHERE location = 'header' AND menu_id IS NOT NULL
  ) THEN RETURN NEW; END IF;

  INSERT INTO legura_menus (id, name) VALUES (header_id, 'Main menu');
  INSERT INTO legura_menu_routes (menu_id, target, position) VALUES (header_id, 'home', 10);
  UPDATE legura_menu_locations SET menu_id = header_id WHERE location = 'header';

  IF NEW.starter = 'basic' THEN
    INSERT INTO legura_posts (id, title, slug, body, status, created_by) VALUES (
      '00000000-0000-4000-8000-000000000003', 'Hello world!', 'hello-world',
      'Welcome to Legura! This is your first post. Edit it to share your own story, or remove it and start fresh.',
      'published', NEW.admin_id
    );
    INSERT INTO legura_pages (id, title, slug, body, status) VALUES (
      about_id, 'About', 'about',
      'Welcome! This is the About page. Edit it to tell visitors who you are and what this site is about.', 'published'
    );
    INSERT INTO legura_menus (id, name) VALUES (footer_id, 'Footer menu');
    INSERT INTO legura_menu_items (menu_id, page_id, position) VALUES
      (header_id, about_id, 20), (footer_id, about_id, 10);
    INSERT INTO legura_menu_routes (menu_id, target, position) VALUES
      (header_id, 'blog', 30), (footer_id, 'blog', 20);
    UPDATE legura_menu_locations SET menu_id = footer_id WHERE location = 'footer';
  END IF;
  RETURN NEW;
END;
$$;
CREATE TRIGGER legura_seed_site AFTER INSERT ON legura_installation
  FOR EACH ROW EXECUTE FUNCTION legura_seed_site();
