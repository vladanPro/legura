\set ON_ERROR_STOP on

BEGIN;
INSERT INTO legura_users (id, email, role) VALUES
  ('owner', 'owner@example.test', 'admin'),
  ('editor', 'editor@example.test', 'editor');
INSERT INTO legura_installation (id, site_name, admin_id, starter)
  VALUES (1, 'Postgres baseline', 'owner', 'basic');

DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM legura_posts WHERE slug = 'hello-world' AND status = 'published' AND created_by = 'owner'
                 AND created_at ~ '^[0-9-]+T[0-9:]+Z$')
     OR NOT EXISTS (SELECT 1 FROM legura_pages WHERE slug = 'about' AND status = 'published')
     OR (SELECT count(*) FROM legura_navigation_entries) <> 5 THEN
    RAISE EXCEPTION 'Basic starter did not seed its expected content';
  END IF;
  BEGIN
    INSERT INTO legura_users (id, email, role) VALUES ('duplicate', 'OWNER@example.test', 'admin');
    RAISE EXCEPTION 'Case-insensitive email uniqueness failed';
  EXCEPTION WHEN unique_violation THEN NULL;
  END;
  BEGIN
    UPDATE legura_users SET role = 'editor' WHERE id = 'owner';
    RAISE EXCEPTION 'Installation owner was demoted';
  EXCEPTION WHEN check_violation THEN NULL;
  END;
  BEGIN
    DELETE FROM legura_users WHERE id = 'owner';
    RAISE EXCEPTION 'Installation owner was deleted';
  EXCEPTION WHEN check_violation THEN NULL;
  END;
END;
$$;

INSERT INTO ax_sessions (id, subject, data_json, created_at_unix, last_seen_at_unix, expires_at_unix)
  VALUES ('before-change', 'editor', '{}', 1, 1, 2);
UPDATE legura_users SET status = 'inactive', session_generation = 'new' WHERE id = 'editor';

DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM ax_sessions WHERE subject = 'editor') THEN
    RAISE EXCEPTION 'Account change did not revoke sessions';
  END IF;
  BEGIN
    INSERT INTO ax_sessions (id, subject, data_json, created_at_unix, last_seen_at_unix, expires_at_unix)
      VALUES ('stale', 'editor', '{}', 1, 1, 2);
    RAISE EXCEPTION 'Inactive account acquired a session';
  EXCEPTION WHEN check_violation THEN NULL;
  END;
END;
$$;

INSERT INTO legura_media_cleanup (id, store_id) VALUES (repeat('a',64), 'test');
DO $$
BEGIN
  BEGIN
    INSERT INTO legura_media (id, store_id, content_type, byte_size, width, height, sha256)
      VALUES (repeat('a',64), 'test', 'image/png', 1, 1, 1, repeat('a',64));
    RAISE EXCEPTION 'Pending media cleanup key was reused';
  EXCEPTION WHEN check_violation THEN NULL;
  END;
END;
$$;
ROLLBACK;

BEGIN;
INSERT INTO legura_users (id, email, role) VALUES ('owner', 'owner@example.test', 'admin');
INSERT INTO legura_installation (id, site_name, admin_id, starter) VALUES (1, 'Blank Postgres', 'owner', 'blank');
DO $$
BEGIN
  IF (SELECT count(*) FROM legura_navigation_entries WHERE href = '/') <> 1
     OR EXISTS (SELECT 1 FROM legura_posts) OR EXISTS (SELECT 1 FROM legura_pages) THEN
    RAISE EXCEPTION 'Blank starter seeded unexpected content';
  END IF;
END;
$$;
ROLLBACK;
