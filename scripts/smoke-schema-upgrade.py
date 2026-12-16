"""Rehearse a native package upgrade using disposable copies only."""

import argparse
from contextlib import closing
from datetime import datetime, timezone
from hashlib import file_digest
from html import unescape
import importlib.util
import json
from pathlib import Path
import re
import shutil
import socket
import sqlite3
import subprocess
from tempfile import TemporaryDirectory
from xml.etree import ElementTree


spec = importlib.util.spec_from_file_location(
    "legura_http_smoke", Path(__file__).with_name("smoke-native-archive.py")
)
fixture = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fixture)


def settings(path):
    return dict(line.split("=", 1) for line in path.read_text().splitlines())


def hashes(paths):
    def digest(path):
        with path.open("rb") as handle:
            return file_digest(handle, "sha256").hexdigest()

    return [digest(path) for path in paths]


def migration_history(path):
    with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as db:
        return db.execute(
            "SELECT version, name, checksum FROM _axonyx_migrations ORDER BY version"
        ).fetchall()


def pending_migrations(prior, current):
    assert prior and current, "Migration histories must not be empty"
    assert current[:len(prior)] == prior, "Prior migrations are not an exact candidate prefix"
    pending = len(current) - len(prior)
    assert pending > 0, "Schema upgrade must exercise at least one pending migration"
    return pending


def content_snapshot(path):
    with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as db:
        tables = db.execute(
            "SELECT name FROM sqlite_schema WHERE type='table' AND name GLOB 'legura_*' "
            "AND name NOT IN ('legura_plugins','legura_post_seo','legura_page_seo','legura_home_seo') ORDER BY name"
        ).fetchall()
        return {
            name: sorted(db.execute(
                "SELECT id,title,slug,body,status,trashed FROM legura_pages"
                if name == "legura_pages" else 'SELECT * FROM "' + name.replace('"', '""') + '"'
            ).fetchall(), key=repr)
            for (name,) in tables
        }


def seed_plugin_content(package, port):
    with fixture.server(package, port, bricktory=True):
        admin = login()
        _, headers = admin.action("/admin/pages/new", "CreatePage", fields={
            "title": "Plugin upgrade", "slug": "plugin-upgrade", "editor": "bricktory",
        })
        route = headers["Location"]
        assert re.fullmatch(r"/admin/bricktory/[0-9a-f-]{36}", route), route
        page_id = route.rsplit("/", 1)[1]
        published = '{"version":1,"blocks":[{"kind":"text","text":"Plugin public layout"}]}'
        draft = '{"version":1,"blocks":[{"kind":"text","text":"Private plugin draft"}]}'
        admin.action(route, "SaveBricktoryDraft", fields={"id": page_id, "document": published})
        admin.action(route, "PublishBricktoryLayout", fields={"id": page_id, "expected_document": published})
        admin.action(route, "SaveBricktoryDraft", fields={"id": page_id, "document": draft})
        public, _ = fixture.Client().request("/pages/plugin-upgrade", 200)
        assert b"Plugin public layout" in public and b"Private plugin draft" not in public
        return page_id


def verify_plugin_upgrade(candidate, database, port, page_id, image_url, image_bytes):
    route = f"/admin/bricktory/{page_id}"

    def verify_public(editor_enabled):
        guest = fixture.Client()
        public, _ = guest.request("/pages/plugin-upgrade", 200)
        assert b"Plugin public layout" in public and b"Private plugin draft" not in public
        assert fixture.verify_public(image_url) == image_bytes
        guest.request(route, 403 if editor_enabled else 404)

    with closing(sqlite3.connect(f"{database.as_uri()}?mode=ro", uri=True)) as db:
        assert db.execute("SELECT COUNT(*) FROM legura_plugins").fetchone() == (0,)
    with fixture.server(candidate, port):
        admin = login()
        admin.request(route, 404)
        verify_public(False)
    with fixture.server(candidate, port, bricktory=True):
        admin = login()
        editor, _ = admin.request(route, 200)
        assert b"Private plugin draft" in editor
        verify_public(True)
        admin.action("/admin/plugins", "SetPluginEnabled", fields={"plugin": "bricktory", "enabled": "false"})
        admin.request(route, 404)
    with fixture.server(candidate, port, bricktory=True):
        admin = login()
        admin.request(route, 404)
        verify_public(False)
        admin.action("/admin/plugins", "SetPluginEnabled", fields={"plugin": "bricktory", "enabled": "true"})
    with fixture.server(candidate, port):
        editor, _ = login().request(route, 200)
        assert b"Private plugin draft" in editor
        verify_public(True)


def seed_prior(package, port, blank_starter=False):
    data = package / "data"
    media = data / "media"
    media.mkdir(parents=True, mode=0o700)
    data.chmod(0o700)
    database = data / "legura.db"
    fixture.maintenance(package, "init", database)
    fixture.maintenance(package, "config-local", package)
    config = package / ".env"
    token = settings(config)["AX_SECRET_SETUP_TOKEN"]
    with config.open("a") as out:
        out.write("AX_SECRET_MEDIA_DRIVER=local\n"
                  f"AX_SECRET_MEDIA_ROOT={media.as_posix()}\n"
                  "AX_SECRET_MEDIA_STORE_ID=local-media\n")
    with fixture.server(package, port):
        client = fixture.Client()
        installation = {
            "siteName": "Schema upgrade proof", "email": fixture.EMAIL,
            "password": fixture.PASSWORD, "setupToken": token,
        }
        if blank_starter:
            installation["starter"] = "blank"
        client.action("/setup", "Install", fields=installation)
        client.action("/admin/posts/new", "CreatePost", fields={
            "title": "Clean Linux proof", "slug": "clean-linux",
            "body": "Native package proof", "status": "published",
        })
        listing, _ = client.request("/admin/posts", 200)
        post = re.search(rb'/admin/posts/([0-9a-f-]{36})/edit', listing)
        assert post, "Prior package did not list its published post"
        post_id = post[1].decode()
        result, _ = client.action("/admin/media", "UploadLibraryImage", 200, upload=fixture.PNG)
        uploaded = json.loads(result)
        assert uploaded["ok"] and uploaded["value"]["storage"] == "local-media"
        image_id = uploaded["value"]["id"]
        client.action(f"/admin/posts/{post_id}/image", "SetPostImage", fields={
            "id": post_id, "media_id": image_id, "alt": "Preserve this image",
        })
        image_url = f"/api/post-images/clean-linux/{image_id}"
        assert fixture.verify_public(image_url) == (media / image_id).read_bytes()
    return database, media, image_id, image_url


def login():
    client = fixture.Client()
    client.request("/admin", 403)
    client.action("/login", "SignIn", fields={"email": fixture.EMAIL, "password": fixture.PASSWORD})
    client.request("/admin", 200)
    return client


SPARK_ADDRESS = "https://example.test/journal"
SPARK_POST = ("Archive <post>", "Restored & published", 0)
SPARK_PAGE = ("Archive <page>", "Restored & excluded", 1)
SPARK_HOME = ("Archive <home>", "Restored & homepage")


def spark_snapshot(database):
    with closing(sqlite3.connect(f"{database.as_uri()}?mode=ro", uri=True)) as db:
        return {
            "plugins": db.execute("SELECT id, enabled FROM legura_plugins ORDER BY id").fetchall(),
            "posts": db.execute("SELECT title, description, noindex FROM legura_post_seo").fetchall(),
            "pages": db.execute("SELECT title, description, noindex FROM legura_page_seo").fetchall(),
            "home": db.execute("SELECT title, description FROM legura_home_seo").fetchall(),
        }


def verify_restored_spark(guest, image_url, image_bytes):
    home, _ = guest.request("/", 200)
    head = home.decode().split("</head>", 1)[0]
    assert [unescape(title) for title in re.findall(r"<title>(.*?)</title>", head)] == [SPARK_HOME[0]]
    descriptions = re.findall(r'<meta(?=[^>]*name="description")(?=[^>]*content="([^"]*)")[^>]*>', head)
    assert [unescape(value) for value in descriptions] == [SPARK_HOME[1]]
    for path, (title, description, noindex) in (
        ("/posts/clean-linux", SPARK_POST), ("/pages/plugin-upgrade", SPARK_PAGE),
    ):
        response, _ = guest.request(f"{path}?ignored=tracking", 200)
        head = response.decode().split("</head>", 1)[0]
        for name, value in (
            ("og:title", title), ("og:description", description), ("og:url", SPARK_ADDRESS + path),
        ):
            matches = re.findall(
                r'<meta(?=[^>]*property="' + re.escape(name) + r'")(?=[^>]*content="([^"]*)")[^>]*>',
                head,
            )
            assert [unescape(match) for match in matches] == [value], (path, name)
        assert ('content="noindex, follow"' in head) == bool(noindex), path
        if path.startswith("/pages/"):
            assert b"Plugin public layout" in response and b"Private plugin draft" not in response
        else:
            assert f'content="{SPARK_ADDRESS}{image_url}"' in head
    sitemap, headers = guest.request("/sitemap.xml", 200)
    assert headers.get_content_type() == "application/xml"
    ns = {"s": "http://www.sitemaps.org/schemas/sitemap/0.9"}
    urls = {node.text for node in ElementTree.fromstring(sitemap).findall("s:url/s:loc", ns)}
    assert SPARK_ADDRESS + "/posts/clean-linux" in urls
    assert SPARK_ADDRESS + "/pages/plugin-upgrade" not in urls
    assert fixture.verify_public(image_url) == image_bytes


def spark_backup_roundtrip(candidate, candidate_package, recovery, root, port, page_id, image_url, image_bytes):
    database = recovery / "database.sqlite"
    media = recovery / "media" / "local-media"
    archive = root / "after-spark.legura"
    with closing(sqlite3.connect(f"{database.as_uri()}?mode=ro", uri=True)) as db:
        post_id, = db.execute("SELECT id FROM legura_posts WHERE slug='clean-linux'").fetchone()
    bricktory_route = f"/admin/bricktory/{page_id}"
    assert spark_snapshot(database) == {"plugins": [("bricktory", 1)], "posts": [], "pages": [], "home": []}
    with fixture.server(candidate, port):
        admin = login()
        admin.request(bricktory_route, 200)
        admin.request(f"/admin/seo/posts/{post_id}", 404)
        guest = fixture.Client()
        guest.request("/sitemap.xml", 404)
        admin.action("/admin/plugins", "SetPluginEnabled", fields={"plugin": "spark", "enabled": "true"})
        admin.action("/admin/seo/home", "SaveSparkHomeSettings", fields=dict(zip(("title", "description"), SPARK_HOME)))
        for collection, content_id, (title, description, noindex) in (
            ("posts", post_id, SPARK_POST), ("pages", page_id, SPARK_PAGE),
        ):
            route = f"/admin/seo/{collection}/{content_id}"
            admin.action(route, "SaveSparkSettings", fields={
                "collection": collection, "id": content_id, "title": title,
                "description": description, "noindex": noindex,
            })
        verify_restored_spark(guest, image_url, image_bytes)
        fixture.maintenance(candidate, "archive-backup", database, "local-media", media, archive)

    expected = {
        "plugins": [("bricktory", 1), ("spark", 1)],
        "posts": [SPARK_POST], "pages": [SPARK_PAGE], "home": [SPARK_HOME],
    }
    assert spark_snapshot(database) == expected
    fixture.maintenance(candidate, "archive-verify", archive)
    restored = root / "spark-restored"
    fixture.maintenance(candidate, "archive-restore", archive, restored)
    fixture.maintenance(candidate, "archive-check-recovery", archive, restored)
    restored_database = restored / "database.sqlite"
    assert spark_snapshot(restored_database) == expected
    assert migration_history(restored_database) == migration_history(database)
    assert content_snapshot(restored_database) == content_snapshot(database)

    restored_package = root / "restored-package"
    shutil.copytree(candidate_package, restored_package)
    fixture.maintenance(restored_package, "config-recovery", archive, restored, restored_package, "local-http")
    assert settings(restored_package / ".env")["AX_SECRET_SESSION_KEY"] != settings(candidate / ".env")["AX_SECRET_SESSION_KEY"]
    for _ in range(2):
        with fixture.server(restored_package, port):
            admin = login()
            admin.request(bricktory_route, 200)
            form, _ = admin.request("/admin/seo/home", 200)
            assert all(value in unescape(form.decode()) for value in SPARK_HOME)
            for route, (title, description, _) in (
                (f"/admin/seo/posts/{post_id}", SPARK_POST), (f"/admin/seo/pages/{page_id}", SPARK_PAGE),
            ):
                form, _ = admin.request(route, 200)
                assert title in unescape(form.decode()) and description in unescape(form.decode())
            verify_restored_spark(fixture.Client(), image_url, image_bytes)
    return archive


def verify_trash_counts(admin, posts, pages):
    overview, _ = admin.request("/admin", 200)
    for kind, count in (("Posts", posts), ("Pages", pages)):
        link = f'href="/admin/{kind.lower()}?status=trash"'
        label = f"{kind} in Trash: {count}"
        assert re.search(rb'<a[^>]*' + re.escape(link.encode()) + rb'[^>]*>\s*' + label.encode() + rb'\s*</a>', overview), label


def verify_users(admin):
    guest = fixture.Client()
    route = "/admin/users"
    guest.request(route, 403)
    listing, _ = admin.request(route, 200)
    assert b"User accounts" in listing and b"Actions" in listing
    assert fixture.EMAIL.encode() in listing and b">admin</" in listing
    match = re.search(rb'href="(/admin/users/[0-9a-f-]{36})"', listing)
    assert match, "Missing account details action"
    detail = match[1].decode()
    guest.request(detail, 403)
    account, _ = admin.request(detail, 200)
    assert b"Back to users" in account and fixture.EMAIL.encode() in account
    admin.request(route + "/missing", 404)


def verify_page_trash(admin, database):
    guest = fixture.Client()
    route = "/admin/pages"
    public = "/pages/o-nama"
    listing, _ = admin.request(route, 200)
    match = re.search(rb'href="(/admin/pages/[0-9a-f-]{36}/edit)"[^>]*>\s*About us\s*</a>', listing)
    assert match
    edit = match[1].decode()
    fields = {"id": edit.split("/")[-2]}
    delete = edit.removesuffix("edit") + "delete"
    update = dict(fields, title="About us", body="Page proof", status="published")

    admin.request(delete, 404)
    admin.action(delete, "DeletePage", 404, fields=dict(fields, confirmSlug="o-nama"))
    guest.action(route, "TrashPage", 403, fields=fields)
    editor, _ = admin.request(edit, 200)
    assert b"Move to Trash" in editor
    _, headers = admin.action(route, "TrashPage", fields=fields)
    assert headers["Location"] == route + "?status=trash"
    verify_trash_counts(admin, posts=0, pages=1)
    guest.request(public, 404)
    active, _ = admin.request(route, 200)
    assert edit.encode() not in active
    trash, _ = admin.request(route + "?status=trash", 200)
    assert delete.encode() in trash and b"Restore as draft" in trash
    matched, _ = admin.request(route + "?status=trash&q=about", 200)
    assert delete.encode() in matched
    missing, _ = admin.request(route + "?status=trash&q=read", 200)
    assert b"No matching pages" in missing and delete.encode() not in missing
    admin.request(edit, 404)
    admin.request(edit.removesuffix("edit") + "preview", 404)
    admin.action(edit, "UpdatePage", 404, fields=update)
    guest.action(route, "RestorePage", 403, fields=fields)

    def assert_hidden():
        assert fixture.public_menu(guest, b"Public navigation") == [b"/pages/read-me"]
        assert not fixture.public_menu(guest, b"Footer navigation")

    assert_hidden()
    admin.action(route, "RestorePage", fields=fields)
    verify_trash_counts(admin, posts=0, pages=0)
    guest.request(public, 404)
    assert_hidden()
    admin.request(edit, 200)
    with closing(sqlite3.connect(database)) as db:
        assert db.execute("SELECT status, trashed FROM legura_pages WHERE id = ?", (fields["id"],)).fetchone() == ("draft", 0)
    admin.action(edit, "UpdatePage", fields=update)
    fixture.verify_navigation_persistence(guest)

    admin.action(route, "TrashPage", fields=fields)
    admin.request(delete, 200)
    admin.action(delete, "DeletePage", 422, fields=dict(fields, confirmSlug="wrong"))
    guest.action(delete, "DeletePage", 403, fields=dict(fields, confirmSlug="o-nama"))
    admin.action(delete, "DeletePage", fields=dict(fields, confirmSlug="o-nama"))
    verify_trash_counts(admin, posts=0, pages=0)
    admin.request(delete, 404)
    guest.request(public, 404)
    assert_hidden()
    with closing(sqlite3.connect(database)) as db:
        remaining, = db.execute("SELECT COUNT(*) FROM legura_menu_items WHERE page_id = ?", (fields["id"],)).fetchone()
        assert remaining == 0, "A permanently deleted page left menu references"


def verify_page_search(admin):
    route = "/admin/pages"
    match, _ = admin.request(route + "?q=%20aBoUt%20", 200)
    assert b"About us" in match and b"Read me" not in match
    missing, _ = admin.request(route + "?q=%25", 200)
    assert b"No matching pages" in missing
    for number in range(1, 12):
        admin.action(route + "/new", "CreatePage", fields={
            "title": f"Search fixture {number:02}",
            "slug": f"search-fixture-{number:02}",
            "body": "Search result",
        })
    first, _ = admin.request(route + "?q=search+fixture", 200)
    assert b"Search fixture 01" in first and b"Search fixture 11" not in first
    assert b"Next page" in first and b'value="search fixture"' in first
    second, _ = admin.request(route + "?q=search+fixture&page=2", 200)
    assert b"Search fixture 11" in second and b"Search fixture 01" not in second
    assert b"Previous page" in second and b"Next page" not in second


def verify_content_permissions(database):
    with closing(sqlite3.connect(database)) as db, db:
        password_hash, = db.execute("SELECT password_hash FROM legura_credentials WHERE email = ?", (fixture.EMAIL,)).fetchone()
        for role in ("editor", "subscriber"):
            email = f"{role}@example.test"
            db.execute("INSERT INTO legura_users (id, email, role) VALUES (?, ?, ?)", (role, email, role))
            db.execute("INSERT INTO legura_credentials (user_id, email, password_hash) VALUES (?, ?, ?)", (role, email, password_hash))

    def sign_in(role, landing):
        client = fixture.Client()
        _, headers = client.action("/login", "SignIn", fields={"email": f"{role}@example.test", "password": fixture.PASSWORD})
        assert headers["Location"] == landing
        client.request(landing, 200)
        return client

    editor = sign_in("editor", "/admin/posts")
    subscriber = sign_in("subscriber", "/admin/profile")
    for route in ("/admin/settings", "/admin/users", "/admin/media"):
        editor.request(route, 403)
    for route in ("/admin/posts", "/admin/posts/new", "/admin/pages", "/admin/pages/new"):
        page, _ = editor.request(route, 200)
        nav = re.search(rb'<nav[^>]*aria-label="Administration"[^>]*>(.*?)</nav>', page, re.S)
        assert nav, route
        assert b'href="/admin/posts"' in nav[1] and b'href="/admin/pages"' in nav[1]
        assert b'href="/admin/profile"' in nav[1], route
        for admin_link in (b"/admin", b"/admin/media", b"/admin/settings", b"/admin/users"):
            assert b'href="' + admin_link + b'"' not in nav[1], (route, admin_link)
        assert b"Sign out" in nav[1] and b"name=SignOut" in nav[1]
        subscriber.request(route, 403)
    fields = {"title": "Editor permission proof", "slug": "editor-proof", "body": "Test content", "status": "draft"}
    subscriber.action("/admin/posts/new", "CreatePost", 403, fields=fields)
    editor.action("/admin/posts/new", "CreatePost", fields=fields)
    with closing(sqlite3.connect(database)) as db:
        post_id, author = db.execute("SELECT id, created_by FROM legura_posts WHERE slug = 'editor-proof'").fetchone()
    assert author == "editor"
    route = f"/admin/posts/{post_id}"
    edit, _ = editor.request(route + "/edit", 200)
    assert b"Choose featured image" not in edit
    editor.request(route + "/preview", 200)
    editor.request(route + "/image", 403)
    editor.action(route + "/edit", "UpdatePost", fields=dict(fields, id=post_id, title="Edited by the editor"))
    editor.action("/admin/posts", "TrashPost", fields={"id": post_id})
    trash, _ = editor.request("/admin/posts?status=trash&q=Edited", 200)
    assert b"Restore as draft" in trash and b"Delete permanently" not in trash
    editor.action(route + "/delete", "DeletePost", 403, fields={"id": post_id, "confirmSlug": "editor-proof"})
    editor.action("/admin/posts", "RestorePost", fields={"id": post_id})
    editor.action("/admin", "SignOut")
    editor.request("/admin/posts", 403)


def verify_post_creation(admin, database):
    before = datetime.now(timezone.utc).replace(microsecond=0)
    fields = {"title": "Writer proof", "slug": "writer-proof", "body": "New post", "status": "published"}
    admin.action("/admin/posts/new", "CreatePost", fields=dict(fields, created_by="untrusted", created_at="2000-01-01"))
    with closing(sqlite3.connect(database)) as db:
        assert db.execute("SELECT created_by, created_at FROM legura_posts WHERE slug = 'clean-linux'").fetchone() == (None, None)
        post_id, author_id, author, created = db.execute(
            """SELECT p.id, p.created_by, u.email, p.created_at FROM legura_posts p
            JOIN legura_users u ON u.id = p.created_by WHERE p.slug = 'writer-proof'"""
        ).fetchone()
    assert author == fixture.EMAIL
    assert before <= datetime.fromisoformat(created) <= datetime.now(timezone.utc)
    listing, _ = admin.request("/admin/posts", 200)
    assert b"Unknown" in listing and author.encode() in listing
    assert f'datetime="{created}"'.encode() in listing
    assert created[:10].encode() in listing
    story, _ = fixture.Client().request("/posts/writer-proof", 200)
    assert author.encode() not in story
    admin.action(f"/admin/posts/{post_id}/edit", "UpdatePost", fields=dict(fields, id=post_id, title="Updated proof"))
    admin.action("/admin/posts", "TrashPost", fields={"id": post_id})
    admin.action("/admin/posts", "RestorePost", fields={"id": post_id})
    with closing(sqlite3.connect(database)) as db:
        assert db.execute("SELECT created_by, created_at FROM legura_posts WHERE id = ?", (post_id,)).fetchone() == (author_id, created)


def verify_general_settings(admin):
    route = "/admin/settings"
    customize = "/admin/appearance/customize"
    guest = fixture.Client()
    guest.request(route, 403)
    guest.request(customize, 403)
    page, _ = admin.request(route, 200)
    assert fixture.EMAIL.encode() in page
    branding, _ = admin.request(customize, 200)
    assert b"Schema upgrade proof" in branding
    assert re.search(rb'<option(?=[^>]*\bvalue="1")(?=[^>]*\bselected)[^>]*>\s*Monday', page)
    identity = {
        "site_title": "Editorial Test", "tagline": "Governed by Legura",
        "site_icon": "/assets/fixture-icon.png",
    }
    contact = {
        "legura_url": "https://admin.example.test",
        "site_address": "https://site.example.test", "admin_email": "contact@example.test",
    }
    locale = {"site_language": "en", "timezone": "Europe/Belgrade", "date_format": "dd/mm/yyyy", "time_format": "12h", "week_start": 0}
    guest.action(customize, "SaveSiteIdentity", 403, fields=identity)
    guest.action(route, "SaveSiteContact", 403, fields=contact)
    admin.action(customize, "SaveSiteIdentity", 422, fields=dict(identity, site_icon="//elsewhere.test/favicon.png"))
    admin.action(customize, "SaveSiteIdentity", fields=identity)
    admin.action(route, "SaveSiteContact", fields=contact)
    admin.action(route, "SaveSiteLocale", 422, fields=dict(locale, week_start=7))
    admin.action(route, "SaveSiteLocale", fields=locale)
    page, _ = admin.request(route, 200)
    for value in contact.values():
        assert value.encode() in page, value
    branding, _ = admin.request(customize, 200)
    for value in identity.values():
        assert value.encode() in branding, value
    assert b"contact@example.test" not in branding
    assert re.search(rb'<option(?=[^>]*\bvalue="0")(?=[^>]*\bselected)[^>]*>\s*Sunday', page)
    homepage, _ = guest.request("/", 200)
    assert b"Editorial Test" in homepage and b"Governed by Legura" in homepage
    assert re.search(rb'<img[^>]*src="/assets/fixture-icon.png"[^>]*>', homepage)
    assert b"contact@example.test" not in homepage
    posts, _ = admin.request("/admin/posts", 200)
    assert b"Created (Europe/Belgrade)" in posts
    assert re.search(rb'<time datetime="[^"]+Z">\s*\d{2}/\d{2}/\d{4} \d{1,2}:\d{2} (AM|PM)\s*</time>', posts)


def verify_released_categories(candidate, database, image_url, image, port, original_post):
    """Prove the new category schema works with a genuinely older post and image."""
    with closing(sqlite3.connect(f"{database.as_uri()}?mode=ro", uri=True)) as db:
        post = db.execute(
            "SELECT id,created_by,created_at FROM legura_posts WHERE slug='clean-linux'"
        ).fetchone()
        assert post and post[1] and post[2], "Prior release did not persist authorship"
        assert post == original_post, "Migration changed original post authorship"
        assert db.execute("SELECT COUNT(*) FROM legura_categories").fetchone() == (0,)
    with fixture.server(candidate, port):
        admin = login()
        guest = fixture.Client()
        admin.request("/setup", 403)
        guest.request("/admin/categories", 403)
        guest.request("/categories/upgrade-proof", 404)
        admin.action("/admin/categories", "CreateCategory", fields={
            "name": "Upgrade proof", "slug": "upgrade-proof",
        })
        with closing(sqlite3.connect(f"{database.as_uri()}?mode=ro", uri=True)) as db:
            category = db.execute(
                "SELECT id FROM legura_categories WHERE slug='upgrade-proof'"
            ).fetchone()[0]
        route = f"/admin/posts/{post[0]}/categories"
        fields = {"id": post[0], "category_id": category, "assigned": 1}
        guest.action(route, "SetPostCategory", 403, fields=fields)
        _, headers = admin.action(route, "SetPostCategory", fields=fields)
        assert headers["Location"].startswith(route), "Category redirect was not a URL"
        catalog, _ = guest.request("/categories", 200)
        assert b"Upgrade proof" in catalog
        archive, headers = guest.request("/categories/upgrade-proof", 200)
        assert headers["Cache-Control"] == "no-store"
        assert b"Clean Linux proof" in archive
        story, _ = guest.request("/posts/clean-linux", 200)
        assert b'/categories/upgrade-proof' in story
        assert fixture.verify_public(image_url) == image.read_bytes()
        admin.action("/admin/posts", "TrashPost", fields={"id": post[0]})
        guest.request("/categories/upgrade-proof", 404)
        guest.request(image_url, 404)
        admin.action("/admin/posts", "RestorePost", fields={"id": post[0]})
        guest.request("/categories/upgrade-proof", 404)
        admin.action(f"/admin/posts/{post[0]}/edit", "UpdatePost", fields={
            "id": post[0], "title": "Clean Linux proof", "slug": "clean-linux",
            "body": "Native package proof", "status": "published",
        })
    with fixture.server(candidate, port):
        login().request("/admin/categories", 200)
        fixture.Client().request("/categories/upgrade-proof", 200)
        assert fixture.verify_public(image_url) == image.read_bytes()
    with closing(sqlite3.connect(f"{database.as_uri()}?mode=ro", uri=True)) as db:
        assert db.execute(
            "SELECT id,created_by,created_at FROM legura_posts WHERE slug='clean-linux'"
        ).fetchone() == post, "Upgrade changed original post authorship"
        assert db.execute(
            "SELECT post_id,category_id FROM legura_post_categories"
        ).fetchall() == [(post[0], category)]


def verify_runtime_refresh(candidate, database, image_url, image, port):
    """Edit the recovered post without changing its authorship or exposing drafts."""
    with closing(sqlite3.connect(f"{database.as_uri()}?mode=ro", uri=True)) as db:
        post = db.execute(
            "SELECT id,created_by,created_at FROM legura_posts WHERE slug='clean-linux'"
        ).fetchone()
    assert post and post[1] and post[2]
    with fixture.server(candidate, port):
        admin = login()
        guest = fixture.Client()
        slug = "/posts/clean-linux"
        route = f"/admin/posts/{post[0]}/edit"
        admin.request(route, 200)
        assert fixture.verify_public(image_url) == image.read_bytes()
        fields = {
            "id": post[0], "title": "Fresh & tested", "slug": "clean-linux",
            "body": "Recovered article excerpt", "status": "draft",
        }
        admin.action(route, "UpdatePost", fields=fields)
        draft, _ = guest.request(slug, 404)
        assert b"Recovered article excerpt" not in draft
        guest.request(image_url, 404)
        fields["status"] = "published"
        admin.action(route, "UpdatePost", fields=fields)
        public, _ = guest.request(slug, 200)
        head, separator, _ = public.partition(b"</head>")
        assert separator and head.count(b"<title>") == 1
        assert b"<title>Fresh &amp; tested | Schema upgrade proof</title>" in head
        assert re.search(rb'<meta(?=[^>]*name="description")(?=[^>]*content="Recovered article excerpt")[^>]*>', head)
        assert image_url.encode() in public
        image_body, headers = guest.request(image_url, 200)
        assert headers.get_content_type() == "image/png" and image_body == image.read_bytes()
    with closing(sqlite3.connect(f"{database.as_uri()}?mode=ro", uri=True)) as db:
        assert db.execute(
            "SELECT id,created_by,created_at FROM legura_posts WHERE slug='clean-linux'"
        ).fetchone() == post


CUSTOMIZE_MIGRATIONS = [
    ("20261205000000_023", "homepage"),
    ("20261205010000_024", "site_icon_media"),
]
SPARK_MIGRATIONS = [
    ("20261213000000_029", "spark_seo"),
    ("20261214000000_030", "spark_home_seo"),
]
DINAMIK_MIGRATION = ("20261215000000_031", "dinamik_theme")
PAGE_LAYOUT_MIGRATION = ("20261216000000_032", "page_layout")
LATER_MIGRATIONS = [
    ("20261206000000_025", "bricktory_drafts"),
    ("20261206010000_026", "bricktory_publications"),
    ("20261206020000_027", "blank_home_menu"),
    ("20261212000000_028", "plugins"),
    *SPARK_MIGRATIONS,
    DINAMIK_MIGRATION,
    PAGE_LAYOUT_MIGRATION,
]


def verify_customize_upgrade(candidate, database, image_id, image_url, image, port):
    customize = "/admin/appearance/customize"
    icon_picker = customize + "/icon"
    icon_url = f"/api/site-icon/{image_id}"
    fallback_icon = b'href="/fixture-icon.png"'
    with closing(sqlite3.connect(f"{database.as_uri()}?mode=ro", uri=True)) as db:
        assert db.execute("SELECT homepage_page_id FROM legura_public_theme WHERE id=1").fetchone() == (None,)
        assert db.execute("SELECT site_icon, site_icon_media_id FROM legura_general_settings WHERE id=1").fetchone() == ("/fixture-icon.png", None)
        page_id, = db.execute("SELECT id FROM legura_pages WHERE slug='o-nama'").fetchone()
    with fixture.server(candidate, port):
        guest = fixture.Client()
        guest.request(customize, 403)
        guest.request(icon_url, 404)
        home, _ = guest.request("/", 200)
        assert b"Native package proof" in home and fallback_icon in home
        assert b"Existing tagline" in home
        fixture.verify_public_page(guest)
        fixture.verify_navigation_persistence(guest)
        assert fixture.verify_public(image_url) == image.read_bytes()
        admin = login()
        snapshot, _ = admin.request(customize, 200)
        assert b"Saved preview" in snapshot and b"Latest posts" in snapshot
        contact, _ = admin.request("/admin/settings", 200)
        assert b"previous-contact@example.test" in contact
        admin.action(customize, "SetHomepage", fields={"page_id": page_id})
        admin.action(icon_picker, "SetSiteIcon", fields={"media_id": image_id})

    with fixture.server(candidate, port):
        guest = fixture.Client()
        public, _ = guest.request("/", 200)
        assert b"About us" in public and b"Page proof" in public and b"Native package proof" not in public
        assert f'href="{icon_url}"'.encode() in public
        icon, headers = guest.request(icon_url, 200)
        assert icon == image.read_bytes() and "no-store" in headers["Cache-Control"]
        guest.request(f"/api/media/{image_id}", 403)
        admin = login()
        admin.action(icon_picker, "ClearSiteIcon")
        guest.request(icon_url, 404)
        public, _ = guest.request("/", 200)
        assert fallback_icon in public
        admin.action(f"/admin/pages/{page_id}/edit", "UpdatePage", fields={
            "id": page_id, "title": "About us", "body": "Page proof", "status": "draft",
        })
        home, _ = guest.request("/", 200)
        assert b"Page proof" not in home and b"Native package proof" in home


def rehearse(prior_package, candidate_package, root, port, released_pilot=False, runtime_refresh=False,
             starter_upgrade=False, customize_upgrade=False, bricktory_upgrade=False, plugins_upgrade=False,
             spark_upgrade=False):
    if prior_package == candidate_package:
        raise ValueError("Use separate prior and candidate packages")
    prior = root / "prior"
    candidate = root / "candidate"
    for package, copy in ((prior_package, prior), (candidate_package, candidate)):
        if (package / ".env").exists() or (package / "data").exists():
            raise ValueError("Use fresh, unconfigured packages")
        fixture.maintenance(package, "verify-package", package)
        shutil.copytree(package, copy)

    if released_pilot:
        assert json.loads((prior / "package.json").read_text())["version"] == "0.0.3"
    if runtime_refresh:
        assert json.loads((prior / "package.json").read_text())["version"] == "0.0.5"
        assert json.loads((candidate / "package.json").read_text())["version"] == "0.0.6"
    if starter_upgrade:
        assert json.loads((prior / "package.json").read_text())["version"] == "0.0.6"
    if customize_upgrade:
        assert json.loads((prior / "package.json").read_text())["version"] == "0.0.7"
    if bricktory_upgrade:
        assert json.loads((prior / "package.json").read_text())["version"] == "0.0.8"
    if plugins_upgrade:
        assert json.loads((prior / "package.json").read_text())["version"] == "0.0.9"
    if spark_upgrade:
        assert json.loads((prior / "package.json").read_text())["version"] == "0.0.10"
    if starter_upgrade or customize_upgrade or bricktory_upgrade or plugins_upgrade or spark_upgrade:
        assert json.loads((candidate / "package.json").read_text())["version"] == "0.0.11"

    database, media, image_id, image_url = seed_prior(
        prior, port, blank_starter=customize_upgrade or bricktory_upgrade,
    )
    if spark_upgrade:
        with fixture.server(prior, port):
            admin = login()
            admin.action("/admin/plugins", "SetPluginEnabled", fields={"plugin": "bricktory", "enabled": "true"})
            admin.action("/admin/settings", "SaveSiteContact", fields={
                "admin_email": fixture.EMAIL, "site_address": SPARK_ADDRESS,
            })
    plugin_page = seed_plugin_content(prior, port) if plugins_upgrade or spark_upgrade else None
    prior_content = content_snapshot(database) if plugins_upgrade or spark_upgrade else None
    if starter_upgrade or customize_upgrade or bricktory_upgrade:
        with fixture.server(prior, port):
            admin = login()
            fixture.verify_pages(admin)
            fixture.verify_navigation(admin)
            if customize_upgrade:
                admin.action("/admin/settings", "SaveSiteIdentity", fields={
                    "site_title": "Schema upgrade proof", "tagline": "Existing tagline",
                    "site_icon": "/fixture-icon.png", "admin_email": "previous-contact@example.test",
                })
    original_post = None
    if released_pilot:
        with closing(sqlite3.connect(f"{database.as_uri()}?mode=ro", uri=True)) as db:
            original_post = db.execute(
                "SELECT id,created_by,created_at FROM legura_posts WHERE slug='clean-linux'"
            ).fetchone()
    archive = root / "before.legura"
    fixture.maintenance(prior, "archive-backup", database, "local-media", media, archive)
    original = [database, media / image_id, archive, prior / ".env"]
    before = hashes(original)

    candidate_contract = root / "candidate-contract.db"
    fixture.maintenance(candidate, "init", candidate_contract)
    current_history = migration_history(candidate_contract)
    prior_history = migration_history(database)
    if runtime_refresh:
        assert prior_history == current_history, "Runtime refresh must not change the schema"
        expected_pending = 0
    else:
        expected_pending = pending_migrations(prior_history, current_history)
    if starter_upgrade:
        assert [entry[:2] for entry in current_history[len(prior_history):]] == [
            ("20261203000000_022", "site_starter"),
            *CUSTOMIZE_MIGRATIONS,
            *LATER_MIGRATIONS,
        ], "Starter upgrade must apply the expected public-site migrations"
    if customize_upgrade:
        assert [entry[:2] for entry in current_history[len(prior_history):]] == [*CUSTOMIZE_MIGRATIONS, *LATER_MIGRATIONS], "Unexpected Customize migration history"
    if bricktory_upgrade:
        assert [entry[:2] for entry in current_history[len(prior_history):]] == LATER_MIGRATIONS, "Unexpected Bricktory migration history"
    if plugins_upgrade:
        assert [entry[:2] for entry in current_history[len(prior_history):]] == [
            ("20261212000000_028", "plugins"),
            *SPARK_MIGRATIONS,
            DINAMIK_MIGRATION,
            PAGE_LAYOUT_MIGRATION,
        ], "Unexpected plugin upgrade migration history"
    if spark_upgrade:
        assert [entry[:2] for entry in current_history[len(prior_history):]] == [
            *SPARK_MIGRATIONS, DINAMIK_MIGRATION, PAGE_LAYOUT_MIGRATION,
        ], (
            "Unexpected migration history when upgrading from 0.0.10"
        )
    if released_pilot:
        assert any(
            version == "20261119000000_020" and name == "post_categories"
            for version, name, _ in current_history[len(prior_history):]
        ), "The released-pilot rehearsal must apply the post categories migration"
    workspace = root / "rehearsal"
    report = json.loads(fixture.maintenance(candidate, "upgrade-rehearse", archive, workspace, capture=True))
    assert report["migrations_applied"] == expected_pending and report["archive"]["files"] == 2, report
    migrated = workspace / "rehearsed.legura"
    if plugins_upgrade:
        fixture.maintenance(prior, "archive-verify", archive)
        rejected = subprocess.run(
            [fixture.native_executable(prior, "legura-maintenance"), "archive-verify", migrated],
            cwd=prior, capture_output=True, text=True, timeout=60,
        )
        assert rejected.returncode != 0 and "Unsupported archive contract" in rejected.stderr, "The old reader must reject a new-version backup"
    recovery = workspace / "verified-recovery"
    fixture.maintenance(candidate, "upgrade-preflight", candidate, migrated, recovery)
    assert migration_history(recovery / "database.sqlite") == current_history, "Rehearsed migration history differs from the candidate"
    if plugins_upgrade or spark_upgrade:
        upgraded_database = recovery / "database.sqlite"
        with closing(sqlite3.connect(f"{upgraded_database.as_uri()}?mode=ro", uri=True)) as db:
            assert not db.execute("SELECT 1 FROM legura_pages WHERE layout_id <> 'inherit'").fetchone()
    assert not (candidate / ".env").exists(), "Preflight configured the candidate"
    fixture.maintenance(candidate, "config-recovery", migrated, recovery, candidate, "local-http")
    assert settings(candidate / ".env")["AX_SECRET_SESSION_KEY"] != settings(prior / ".env")["AX_SECRET_SESSION_KEY"]
    restored_image = recovery / "media" / "local-media" / image_id
    assert hashes([restored_image])[0] == before[1], "Migrated archive changed image bytes"

    if spark_upgrade:
        assert content_snapshot(recovery / "database.sqlite") == prior_content
        after = spark_backup_roundtrip(
            candidate, candidate_package, recovery, root, port, plugin_page, image_url, restored_image.read_bytes(),
        )
        fixture.maintenance(prior, "archive-verify", archive)
        rejected = subprocess.run(
            [fixture.native_executable(prior, "legura-maintenance"), "archive-verify", after],
            cwd=prior, capture_output=True, text=True, timeout=60,
        )
        assert rejected.returncode != 0 and "Unsupported archive contract" in rejected.stderr
        assert hashes(original) == before, "Spark rehearsal changed the stopped source or backup"
        return

    if plugins_upgrade:
        recovered_db = recovery / "database.sqlite"
        with closing(sqlite3.connect(f"{recovered_db.as_uri()}?mode=ro", uri=True)) as db:
            assert db.execute("SELECT count(*) FROM legura_post_seo").fetchone() == (0,)
            assert db.execute("SELECT count(*) FROM legura_page_seo").fetchone() == (0,)
        assert content_snapshot(recovered_db) == prior_content, "Plugin migration changed existing CMS content"
        verify_plugin_upgrade(candidate, recovered_db, port, plugin_page, image_url, restored_image.read_bytes())
        assert content_snapshot(recovered_db) == prior_content, "Plugin activation changed existing CMS content"
        after = root / "after-plugins.legura"
        fixture.maintenance(candidate, "archive-backup", recovered_db, "local-media", recovery / "media" / "local-media", after)
        fixture.maintenance(candidate, "archive-verify", after)
        restored = root / "plugins-restored"
        fixture.maintenance(candidate, "archive-restore", after, restored)
        fixture.maintenance(candidate, "archive-check-recovery", after, restored)
        assert content_snapshot(restored / "database.sqlite") == prior_content
        with closing(sqlite3.connect(f"{(restored / 'database.sqlite').as_uri()}?mode=ro", uri=True)) as db:
            assert db.execute("SELECT id,enabled FROM legura_plugins").fetchall() == [("bricktory", 1)]
        assert hashes(original) == before, "Plugin rehearsal changed the stopped source or backup"
        return

    if runtime_refresh:
        verify_runtime_refresh(candidate, recovery / "database.sqlite", image_url, restored_image, port)
        assert hashes(original) == before, "Rehearsal changed the stopped source or backup"
        return

    if customize_upgrade:
        verify_customize_upgrade(candidate, recovery / "database.sqlite", image_id, image_url, restored_image, port)
        assert hashes(original) == before, "Rehearsal changed the stopped source or backup"
        return

    if starter_upgrade or bricktory_upgrade:
        recovered_db = recovery / "database.sqlite"
        verify_runtime_refresh(candidate, recovered_db, image_url, restored_image, port)
        with fixture.server(candidate, port):
            guest = fixture.Client()
            guest.request("/posts/hello-world", 404)
            guest.request("/pages/about", 404)
            fixture.verify_navigation_persistence(guest)
        with closing(sqlite3.connect(f"{recovered_db.as_uri()}?mode=ro", uri=True)) as db:
            assert db.execute("SELECT starter FROM legura_installation").fetchone() == ("blank",)
            assert db.execute("SELECT COUNT(*) FROM legura_menu_routes").fetchone() == (0,)
        assert hashes(original) == before, "Rehearsal changed the stopped source or backup"
        return

    if released_pilot:
        recovered_db = recovery / "database.sqlite"
        verify_released_categories(candidate, recovered_db, image_url, restored_image, port, original_post)
        after = root / "after-categories.legura"
        fixture.maintenance(candidate, "archive-backup", recovered_db, "local-media", recovery / "media" / "local-media", after)
        fixture.maintenance(candidate, "archive-verify", after)
        after_recovery = root / "after-categories-recovery"
        fixture.maintenance(candidate, "archive-restore", after, after_recovery)
        fixture.maintenance(candidate, "archive-check-recovery", after, after_recovery)
        with closing(sqlite3.connect(f"{(after_recovery / 'database.sqlite').as_uri()}?mode=ro", uri=True)) as db:
            assert db.execute("SELECT slug FROM legura_categories").fetchall() == [("upgrade-proof",)]
            assert db.execute("SELECT post_id FROM legura_post_categories").fetchall() == [(original_post[0],)]
        assert hashes(original) == before, "Rehearsal changed the stopped source or backup"
        return

    with fixture.server(candidate, port):
        admin = login()
        admin.request("/setup", 403)
        assert fixture.verify_public(image_url) == restored_image.read_bytes()
        library, _ = admin.request("/admin/media", 200)
        assert f'data-media-id="{image_id}"'.encode() in library
        assert b'type="file"' in library
        fixture.Client().request("/admin/media", 403)
        fixture.verify_pages(admin)
        verify_users(admin)
        fixture.verify_navigation(admin)
        fixture.verify_public_interface(admin)
        fixture.verify_languages(admin)
        admin.action("/admin/language", "SetAdminLanguage", fields={"admin_language": "sr-Latn"})
        guest = fixture.Client()
        story, _ = guest.request("/posts/clean-linux", 200)
        assert b'data-foundry-mode="light"' in story
        assert b'data-foundry="silver"' in story
        admin.action("/admin/appearance/customize", "SetPublicColorMode", fields={"color_mode": "dark"})
        admin.action("/admin/appearance/customize", "SetPublicPalette", fields={"palette": "gold"})
    with fixture.server(candidate, port):
        admin = login()
        page, _ = admin.request("/admin/language", 200)
        assert b"Primeni jezik panela" in page
        fixture.verify_site_language(fixture.Client())
        fixture.verify_navigation_persistence(fixture.Client())
        assert fixture.verify_public(image_url) == restored_image.read_bytes()
        for route in ("/", "/posts", "/posts/clean-linux", "/pages/o-nama"):
            public, _ = fixture.Client().request(route, 200)
            assert re.search(rb'<div(?=[^>]*data-legura-public-theme="default")(?=[^>]*data-foundry="gold")[^>]*data-foundry-mode="dark"', public), route
        posts, _ = admin.request("/admin/posts", 200)
        post = re.search(rb'/admin/posts/([0-9a-f-]{36})/edit', posts)
        assert post
        post_id = post[1].decode()
        verify_trash_counts(admin, posts=0, pages=0)
        admin.action("/admin/posts", "TrashPost", fields={"id": post_id})
        verify_trash_counts(admin, posts=1, pages=0)
        guest = fixture.Client()
        guest.request("/posts/clean-linux", 404)
        guest.request(image_url, 404)
        admin.action("/admin/posts", "RestorePost", fields={"id": post_id})
        guest.request("/posts/clean-linux", 404)
        guest.request(image_url, 404)
        editor, _ = admin.request(f"/admin/posts/{post_id}/edit", 200)
        assert f'/api/media/{image_id}'.encode() in editor
        assert b"Preserve this image" in editor
        verify_page_search(admin)
        verify_page_trash(admin, recovery / "database.sqlite")
        verify_post_creation(admin, recovery / "database.sqlite")
        verify_general_settings(admin)
    with fixture.server(candidate, port):
        admin = login()
        settings_page, _ = admin.request("/admin/settings", 200)
        customize_page, _ = admin.request("/admin/appearance/customize", 200)
        assert b"Editorial Test" in customize_page
        assert b"contact@example.test" in settings_page and b"Europe/Belgrade" in settings_page
        verify_content_permissions(recovery / "database.sqlite")
    assert hashes(original) == before, "Rehearsal changed the stopped source or backup"


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run this smoke with Python assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("prior", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--port", type=int, default=0, help="Loopback port; default: an available port chosen by the OS")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--released-pilot", action="store_true", help="Verify the category upgrade from the 0.0.3 pilot")
    mode.add_argument("--runtime-refresh", action="store_true", help="Verify the same-schema refresh from the 0.0.5 to the 0.0.6 pilot")
    mode.add_argument("--starter-upgrade", action="store_true", help="Upgrade 0.0.6 through the starter and Customize migrations")
    mode.add_argument("--customize-upgrade", action="store_true", help="Rehearse the Customize migrations from 0.0.7 Pilot 1")
    mode.add_argument("--bricktory-upgrade", action="store_true", help="Rehearse the Bricktory and menu migrations from 0.0.8 Pilot 1")
    mode.add_argument("--plugins-upgrade", action="store_true", help="Rehearse plugin activation migration from 0.0.9 Pilot 1; not a release approval")
    mode.add_argument("--spark-upgrade", action="store_true", help="Rehearse Spark upgrade from 0.0.10 Pilot 1 and restore a live backup")
    args = parser.parse_args()
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", args.port))
        port = listener.getsockname()[1]
    fixture.BASE = f"http://127.0.0.1:{port}"
    with TemporaryDirectory(prefix="legura-schema-upgrade-") as scratch:
        rehearse(
            args.prior.resolve(strict=True), args.candidate.resolve(strict=True), Path(scratch), port,
            released_pilot=args.released_pilot, runtime_refresh=args.runtime_refresh, starter_upgrade=args.starter_upgrade,
            customize_upgrade=args.customize_upgrade, bricktory_upgrade=args.bricktory_upgrade,
            plugins_upgrade=args.plugins_upgrade, spark_upgrade=args.spark_upgrade,
        )
    if args.runtime_refresh:
        print("Runtime refresh passed: no migrations, restored login/media, draft privacy and published metadata.")
    elif args.starter_upgrade:
        print("Starter upgrade passed: expected migrations, existing login/content/media and menus preserved; no starter content seeded.")
    elif args.customize_upgrade:
        print("Customize upgrade passed: exact migrations, preserved site and backup, saved selections after restart, and safe fallbacks.")
    elif args.bricktory_upgrade:
        print("Bricktory upgrade passed: exact migrations, existing content and menus preserved, and no starter links seeded.")
    elif args.plugins_upgrade:
        print("Plugin upgrade passed: published 0.0.9 to 0.0.11, exact migrations, retained content, restart overrides, backup recovery and old-reader refusal. Candidate rehearsal only; no publication or service switch authorized.")
    elif args.spark_upgrade:
        print("Spark upgrade passed: published 0.0.10 to 0.0.11, migrations 029/030 only, preserved content and Bricktory, live backup and isolated restore of home/post/page SEO, sharing, sitemap and restart. Old reader rejected the new archive; original installation unchanged.")
    else:
        print("Schema upgrade passed: exact candidate migration history and preserved content.")
