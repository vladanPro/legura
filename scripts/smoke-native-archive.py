"""Exercise a trusted native download candidate without build tools on PATH."""

import base64
from contextlib import contextmanager
from hashlib import file_digest
from http.cookiejar import CookieJar
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import time
import zipfile
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode
from urllib.request import HTTPCookieProcessor, HTTPRedirectHandler, Request, build_opener


BASE = "http://127.0.0.1:3940"
EMAIL = "native@example.test"
PASSWORD = "NativePilot9!"
PNG = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4"
    "nGNwqzjxHwAFFAKG7uYx/AAAAABJRU5ErkJggg=="
)


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


class Client:
    def __init__(self):
        self.opener = build_opener(NoRedirect(), HTTPCookieProcessor(CookieJar()))

    def request(self, path, expected, body=None, headers=None):
        request = Request(BASE + path, data=body, headers=headers or {})
        try:
            response = self.opener.open(request, timeout=3)
        except HTTPError as error:
            response = error
        with response:
            assert response.code == expected, f"{path}: expected {expected}, got {response.code}"
            return response.read(), response.headers

    def action(self, route, name, expected=303, fields=None, upload=None):
        csrf, _ = self.request("/__axonyx/csrf", 200, headers={"Origin": BASE})
        headers = {
            "Origin": BASE,
            "X-Axonyx-CSRF": json.loads(csrf)["token"],
            "Accept": "text/html",
            "Content-Type": "application/x-www-form-urlencoded",
        }
        body = urlencode(fields or {}).encode()
        if upload is not None:
            headers["Accept"] = "application/ax-patch+json"
            headers["Content-Type"] = "multipart/form-data; boundary=legura-smoke"
            body = (
                b'--legura-smoke\r\nContent-Disposition: form-data; name="image"; filename="fixture.png"\r\n'
                b"Content-Type: image/png\r\n\r\n" + upload + b"\r\n--legura-smoke--\r\n"
            )
        query = urlencode({"path": route, "name": name})
        return self.request(f"/__axonyx/action?{query}", expected, body, headers)


def unpack(archive, package):
    package.mkdir()
    if sys.platform == "win32":
        with zipfile.ZipFile(archive) as zipped:
            zipped.extractall(package)
    else:
        with tarfile.open(archive, "r:gz") as tar:
            tar.extractall(package, filter="data")
    assert not (package / ".env").exists()
    assert not (package / "data").exists()


def native_executable(package, name):
    return package / (name + (".exe" if os.name == "nt" else ""))


def maintenance(package, *args, capture=False):
    return subprocess.run(
        [native_executable(package, "legura-maintenance"), *args], cwd=package,
        check=True, timeout=60, stdout=subprocess.PIPE if capture else None, text=capture,
    ).stdout


@contextmanager
def server(package, port=3940, bricktory=False):
    env = {"PATH": os.environ["PATH"], "AXONYX_HOST": "127.0.0.1", "AXONYX_PORT": str(port)}
    if bricktory:
        env["LEGURA_BRICKTORY"] = "1"
    if "SystemRoot" in os.environ:
        env["SystemRoot"] = os.environ["SystemRoot"]
    with subprocess.Popen(
        [native_executable(package, "legura-server")], cwd=package, env=env,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    ) as process:
        try:
            for _ in range(120):
                assert process.poll() is None, "Native server exited before readiness"
                try:
                    Client().request("/__axonyx/ready", 200)
                    break
                except URLError:
                    time.sleep(0.25)
            else:
                raise RuntimeError("Native server did not become ready")
            yield
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
                    raise


def verify_public(image_url):
    guest = Client()
    page, _ = guest.request("/posts/clean-linux", 200)
    assert b"Native package proof" in page and image_url.encode() in page
    image, headers = guest.request(image_url, 200)
    assert headers.get_content_type() == "image/png"
    return image


def verify_pages(client):
    guest = Client()
    guest.request("/admin/pages", 403)
    guest.request("/admin/pages/new", 403)
    client.request("/admin/pages", 200)
    client.request("/admin/pages/new", 200)
    draft = {"title": "About us", "slug": "o-nama", "body": "Page proof <script>fixture()</script>"}
    guest.action("/admin/pages/new", "CreatePage", 403, fields=draft)
    client.action("/admin/pages/new", "CreatePage", 422, fields=dict(draft, slug="About"))
    client.action("/admin/pages/new", "CreatePage", 422, fields=dict(draft, slug="a/b"))
    _, headers = client.action("/admin/pages/new", "CreatePage", fields=draft)
    assert headers["Location"] == "/admin/pages"
    listing, _ = client.request("/admin/pages", 200)
    match = re.search(rb'/admin/pages/[0-9a-f-]{36}/edit', listing)
    assert match and b"About us" in listing
    edit = match[0].decode()
    preview = edit.removesuffix("edit") + "preview"
    client.request(edit, 200)
    guest.request(edit, 403)
    guest.request(preview, 403)
    guest.request("/pages/o-nama", 404)
    saved, _ = client.request(preview, 200)
    assert b"Private preview" in saved and b"Page proof" in saved
    assert b"<script>fixture()</script>" not in saved
    client.action("/admin/pages/new", "CreatePage", 422, fields=draft)
    fields = {
        "id": edit.split("/")[-2],
        "title": draft["title"], "body": draft["body"], "status": "published",
    }
    guest.action(edit, "UpdatePage", 403, fields=fields)
    client.action(edit, "UpdatePage", fields=fields)
    verify_public_page(guest)
    client.action(edit, "UpdatePage", fields=dict(fields, status="draft"))
    guest.request("/pages/o-nama", 404)
    client.action(edit, "UpdatePage", fields=fields)


def verify_public_page(guest):
    page, _ = guest.request("/pages/o-nama", 200)
    assert b"About us" in page and b"Page proof" in page
    assert b"<script>fixture()</script>" not in page
    guest.request("/legura.css", 200)
    guest.request("/login", 200)


def verify_languages(client):
    route = "/admin/language"
    guest = Client()
    guest.request(route, 403)
    guest.action(route, "SetSiteLanguage", 403, fields={"site_language": "sr-Latn"})
    client.action(route, "SetAdminLanguage", 422, fields={"admin_language": "unsupported"})
    client.action(route, "SetAdminLanguage", fields={"admin_language": "sr-Latn"})
    settings, _ = client.request(route, 200)
    assert b"Jezik panela" in settings and b'lang="sr-Latn"' in settings
    public, _ = guest.request("/pages/o-nama", 200)
    assert re.search(rb'<h1[^>]+lang="en"[^>]*>\s*About us', public)
    client.action(route, "SetSiteLanguage", fields={"site_language": "sr-Latn"})
    client.action(route, "SetAdminLanguage", fields={"admin_language": "en"})
    settings, _ = client.request(route, 200)
    assert b"Save admin language" in settings and b"Jezik panela" not in settings
    verify_site_language(guest)


def verify_site_language(guest):
    for route, title in (("/pages/o-nama", b"About us"), ("/posts/clean-linux", b"Clean Linux proof")):
        public, _ = guest.request(route, 200)
        assert re.search(rb'<h1[^>]+lang="sr-Latn"[^>]*>\s*' + title, public), route


def verify_public_interface(admin):
    guest = Client()
    settings = "/admin/language"
    article = "/posts/clean-linux"
    action = "SetPublicInterfaceLanguage"
    french_back = b"Tous les articles"
    chooser = b"legura-language-switcher"

    original, _ = guest.request(article + "?lang=fr", 200)
    assert b"All posts" in original and chooser not in original
    assert re.search(rb'<h1[^>]+lang="en"[^>]*>\s*Clean Linux proof', original)
    guest.action(settings, action, 403, fields={"interface_language": "fr", "interface_switcher": 1})
    admin.action(settings, action, 422, fields={"interface_language": "de", "interface_switcher": 1})
    admin.action(settings, action, fields={"interface_language": "fr", "interface_switcher": 0})
    default_french, _ = guest.request(article + "?lang=en", 200)
    assert french_back in default_french and chooser not in default_french

    admin.action(settings, action, fields={"interface_language": "en", "interface_switcher": 1})
    english, _ = guest.request(article, 200)
    assert f'href="{article}?lang=fr"'.encode() in english
    french, _ = guest.request(article + "?lang=fr", 200)
    assert french_back in french and b'href="/posts?lang=fr"' in french
    assert b'lang="fr"' in french and chooser in french
    assert re.search(rb'<h1[^>]+lang="en"[^>]*>\s*Clean Linux proof', french)
    assert b"Native package proof" in french
    listing, _ = guest.request("/posts?lang=fr", 200)
    assert "Articles publiés".encode() in listing and b"Clean Linux proof" in listing
    assert f'href="{article}?lang=fr"'.encode() in listing
    page, _ = guest.request("/pages/o-nama?lang=fr", 200)
    assert b"Accueil" in page and b"About us" in page
    unsupported, _ = guest.request(article + "?lang=de", 200)
    assert b"All posts" in unsupported and b"?lang=de" not in unsupported
    admin_page, _ = admin.request(settings + "?lang=fr", 200)
    assert b"Save admin language" in admin_page

    admin.action(settings, action, fields={"interface_language": "en", "interface_switcher": 0})
    reset, _ = guest.request(article + "?lang=fr", 200)
    assert b"All posts" in reset and chooser not in reset


def public_menu(client, label, route="/"):
    return [href for href in public_menu_links(client, label, route) if href.startswith(b"/pages/")]


def public_menu_links(client, label, route="/"):
    page, _ = client.request(route, 200)
    nav = re.search(rb'<nav[^>]*aria-label="' + label + rb'"[^>]*>(.*?)</nav>', page, re.S)
    return re.findall(rb'href="([^" ]+)"', nav[1]) if nav else []


def verify_navigation(admin, blank_home=False):
    guest = Client()
    route = "/admin/navigation"
    header = b"Public navigation"
    footer = b"Footer navigation"
    about = b"/pages/o-nama"
    docs = b"/pages/read-me"
    guest.request(route, 403)
    guest.action(route, "CreateMenu", 403, fields={"name": "Unauthorized"})
    assert public_menu_links(guest, header) == ([b"/"] if blank_home else [])
    assert not public_menu(guest, footer)

    def create_menu(name):
        _, headers = admin.action(route, "CreateMenu", fields={"name": name})
        assert headers["Location"] == route
        settings, _ = admin.request(route, 200)
        match = re.search(rb'<option[^>]*value="([0-9a-f-]{36})"[^>]*>\s*' + name.encode() + rb'\s*</option>', settings)
        assert match, name
        return match[1].decode()

    header_id = create_menu("Custom header")
    footer_id = create_menu("Help menu")
    assert header_id != footer_id
    admin.action(route, "CreateMenu", 422, fields={"name": " custom header "})
    for location, menu_id in (("header", header_id), ("footer", footer_id)):
        admin.action(route, "AssignMenu", fields={"location": location, "menu_id": menu_id})
    assert not public_menu(guest, header) and not public_menu(guest, footer)

    def edit_path(title):
        listing, _ = admin.request("/admin/pages", 200)
        match = re.search(rb'href="(/admin/pages/[0-9a-f-]{36}/edit)"[^>]*>\s*' + title + rb'\s*</a>', listing)
        assert match, title
        return match[1].decode()

    def item(menu, edit, position):
        return {"menu_id": menu, "page_id": edit.split("/")[-2], "position": position}

    about_edit = edit_path(b"About us")
    header_item = item(header_id, about_edit, 20)
    footer_item = item(footer_id, about_edit, 10)
    for fields in (header_item, footer_item):
        admin.action(route, "AddMenuPage", fields=fields)
    admin.action(route, "AddMenuPage", 422, fields=header_item)
    assert public_menu(guest, header) == [about]
    assert public_menu(guest, footer) == [about]
    admin.action(route, "UpdateMenuItem", fields=dict(header_item, visible=0))
    assert not public_menu(guest, header)
    assert public_menu(guest, footer) == [about]
    admin.action(route, "UpdateMenuItem", fields=dict(header_item, visible=1))

    fields = {"title": "Read me", "slug": "read-me", "body": "Read the guide."}
    admin.action("/admin/pages/new", "CreatePage", fields=fields)
    docs_edit = edit_path(b"Read me")
    docs_item = item(header_id, docs_edit, 10)
    admin.action(route, "AddMenuPage", 422, fields=docs_item)
    admin.action(docs_edit, "UpdatePage", fields={
        "id": docs_item["page_id"], "title": fields["title"], "body": fields["body"], "status": "published",
    })
    assert public_menu(guest, header) == [about]
    admin.action(route, "AddMenuPage", fields=docs_item)
    assert public_menu(guest, header) == [docs, about]
    admin.action(route, "UpdateMenuItem", fields=dict(header_item, position=5, visible=1))
    assert public_menu(guest, header, "/posts") == [about, docs]

    about_fields = {"id": header_item["page_id"], "title": "About us", "body": "Page proof <script>fixture()</script>"}
    admin.action(about_edit, "UpdatePage", fields=dict(about_fields, status="draft"))
    assert public_menu(guest, header) == [docs] and not public_menu(guest, footer)
    settings, _ = admin.request(f"{route}?menu={header_id}", 200)
    assert b"Draft: not displayed on the public site." in settings
    admin.action(about_edit, "UpdatePage", fields=dict(about_fields, status="published"))
    admin.action(route, "RemoveMenuItem", fields={"menu_id": footer_id, "page_id": footer_item["page_id"]})
    assert not public_menu(guest, footer)
    admin.action(route, "AddMenuPage", fields=footer_item)
    admin.action(route, "ClearMenu", fields={"location": "footer"})
    assert not public_menu(guest, footer)
    admin.action(route, "AssignMenu", fields={"location": "footer", "menu_id": footer_id})
    admin.action("/admin/appearance", "SelectPublicTheme", fields={"theme": "editorial"})
    verify_navigation_persistence(guest)
    admin.action("/admin/appearance", "SelectPublicTheme", fields={"theme": "default"})


def verify_navigation_persistence(guest):
    assert public_menu(guest, b"Public navigation", "/pages/o-nama") == [b"/pages/o-nama", b"/pages/read-me"]
    assert public_menu(guest, b"Footer navigation", "/posts") == [b"/pages/o-nama"]


def verify_basic_site(admin):
    guest = Client()
    route = "/admin/navigation"
    header = b"Public navigation"
    home, about, blog = b"/", b"/pages/about", b"/posts"
    assert public_menu_links(guest, header) == [home, about, blog]
    page, _ = guest.request("/", 200)
    assert b"Basic site proof" in page
    assert page.count(b'<footer class="legura-public-footer">') == 1
    credit = rb'Assembled with\s+<a href="https://axonyx\.dev/">\s*Axonyx\s*</a>'
    assert re.search(credit, page)
    assert re.search(rb'<footer[^>]*>.*?<img[^>]*src="/legura-mark\.svg"', page, re.S)
    assert public_menu_links(guest, b"Footer navigation") == [about, blog]
    assert all(b'href="' + path + b'"' not in page for path in (b"/setup", b"/login", b"/admin"))
    assert b"Hello world!" in page and b"Welcome to Legura!" in page
    assert b'href="/posts/hello-world"' in page
    assert b"Hello world!" in guest.request("/posts", 200)[0]
    assert b"Welcome to Legura!" in guest.request("/posts/hello-world", 200)[0]
    admin.action("/admin/posts/new", "CreatePost", fields={
        "title": "Private starter draft", "slug": "private-starter-draft", "body": "Not public.", "status": "draft",
    })
    page, _ = guest.request("/", 200)
    assert b"Hello world!" in page and b"Private starter draft" not in page
    admin.action("/admin/posts/new", "CreatePost", fields={
        "title": "First real update", "slug": "first-real-update", "body": "The newest public story.", "status": "published",
    })
    page, _ = guest.request("/", 200)
    assert b"The newest public story." in page and b"Hello world!" not in page
    guest.request("/pages/about", 200)
    for theme in ("default", "editorial", "legura"):
        admin.action("/admin/appearance", "SelectPublicTheme", fields={"theme": theme})
        themed_page, _ = guest.request("/posts", 200)
        assert f'data-legura-public-theme="{theme}"'.encode() in themed_page
        assert themed_page.count(b'<footer class="legura-public-footer">') == 1
        assert re.search(rb'<footer[^>]*>.*?<img[^>]*src="/legura-mark\.svg"', themed_page, re.S)
        assert re.search(credit, themed_page), theme
        assert public_menu_links(guest, header) == [home, about, blog], theme
        assert public_menu_links(guest, b"Footer navigation") == [about, blog], theme

    settings, _ = admin.request(route, 200)
    match = re.search(rb'<option[^>]*value="([0-9a-f-]{36})"[^>]*>\s*Main menu\s*</option>', settings)
    assert match, "Starter menu is not editable from Navigation"
    fields = {"menu_id": match[1].decode(), "target": "blog"}
    guest.action(route, "UpdateMenuRoute", 403, fields={**fields, "position": 5, "visible": 1})
    admin.action(route, "UpdateMenuRoute", fields={**fields, "position": 5, "visible": 0})
    assert public_menu_links(guest, header) == [home, about]
    assert public_menu_links(guest, b"Footer navigation") == [about, blog]
    admin.action(route, "UpdateMenuRoute", fields={**fields, "position": 5, "visible": 1})
    assert public_menu_links(guest, header) == [blog, home, about]
    admin.action(route, "RemoveMenuRoute", fields=fields)
    assert public_menu_links(guest, header) == [home, about]
    admin.action(route, "AddMenuRoute", fields={**fields, "position": 30})
    assert public_menu_links(guest, header) == [home, about, blog]

    pages, _ = admin.request("/admin/pages", 200)
    match = re.search(rb'/admin/pages/([0-9a-f-]{36})/edit', pages)
    assert match, "About is not an editable page"
    admin.action("/admin/pages", "TrashPage", fields={"id": match[1].decode()})
    guest.request("/pages/about", 404)
    assert public_menu_links(guest, header) == [home, blog]
    assert public_menu_links(guest, b"Footer navigation") == [blog]


def smoke_basic_site(archive, root):
    package = root / "starter-package"
    unpack(archive, package)
    maintenance(package, "verify-package", package)
    data = package / "data"
    data.mkdir(mode=0o700)
    maintenance(package, "init", data / "legura.db")
    maintenance(package, "config-local", package)
    values = dict(line.split("=", 1) for line in (package / ".env").read_text().splitlines())
    fields = {"siteName": "Basic site proof", "email": EMAIL, "password": PASSWORD,
              "setupToken": values["AX_SECRET_SETUP_TOKEN"], "starter": "basic"}
    with server(package):
        admin = Client()
        form, _ = admin.request("/setup", 200)
        assert b'A basic website' in form and b'A blank site' in form
        admin.action("/setup", "Install", 422, fields={**fields, "starter": "unknown"})
        admin.action("/setup", "Install", fields=fields)
        admin.action("/setup", "Install", 403, fields=fields)
        verify_basic_site(admin)


def smoke(archive, root):
    smoke_basic_site(archive, root)
    original = root / "package"
    candidate = root / "recovered-package"
    unpack(archive, original)
    unpack(archive, candidate)
    maintenance(original, "verify-package", original)
    maintenance(candidate, "verify-package", candidate)
    data = original / "data"
    data.mkdir(mode=0o700)
    media = data / "media"
    media.mkdir(mode=0o700)
    database = data / "legura.db"
    maintenance(original, "init", database)
    maintenance(original, "config-local", original)
    config = original / ".env"
    if os.name != "nt":
        assert config.stat().st_mode & 0o077 == 0, "Configuration is not private"
    values = dict(line.split("=", 1) for line in config.read_text().splitlines())
    with config.open("a") as out:
        out.write(
            "AX_SECRET_MEDIA_DRIVER=local\n"
            f"AX_SECRET_MEDIA_ROOT={media.as_posix()}\n"
            "AX_SECRET_MEDIA_STORE_ID=local-media\n"
        )
    original_config = config.read_bytes()
    with server(original):
        client = Client()
        preview, headers = client.request("/plugins/bricktory-preview.jpg", 200)
        assert headers.get_content_type() == "image/jpeg" and preview.startswith(b"\xff\xd8\xff"), "Plugin preview bytes must match the declared image type"
        client.request("/setup", 200)
        client.action("/setup", "Install", fields={
            "siteName": "Native download candidate", "email": EMAIL, "password": PASSWORD,
            "setupToken": values["AX_SECRET_SETUP_TOKEN"], "starter": "blank",
        })
        client.request("/admin", 200)
        client.request("/setup", 403)
        Client().request("/pages/about", 404)
        Client().request("/posts/hello-world", 404)
        assert b"Hello world!" not in Client().request("/", 200)[0]
        verify_pages(client)
        verify_navigation(client, blank_home=True)
        client.action("/admin/posts/new", "CreatePost", fields={
            "title": "Clean Linux proof", "slug": "clean-linux",
            "body": "Native package proof", "status": "published",
        })
        listing, _ = client.request("/admin/posts", 200)
        match = re.search(rb'/admin/posts/([0-9a-f-]{36})/edit', listing)
        assert match, "Could not find the published post edit link"
        post_id = match[1].decode()
        result, _ = client.action("/admin/media", "UploadLibraryImage", 200, upload=PNG)
        upload = json.loads(result)
        assert upload["ok"] and upload["value"]["storage"] == "local-media"
        image_id = upload["value"]["id"]
        client.action(f"/admin/posts/{post_id}/image", "SetPostImage", fields={
            "id": post_id, "media_id": image_id, "alt": "Fixture image",
        })
        image_url = f"/api/post-images/clean-linux/{image_id}"
        image = verify_public(image_url)
        assert image == (media / image_id).read_bytes()
        verify_public_interface(client)
        verify_languages(client)
        client.action("/admin/language", "SetAdminLanguage", fields={"admin_language": "sr-Latn"})

    backup = root / "backup.legura"
    recovery = root / "inactive"
    maintenance(original, "archive-backup", database, "local-media", media, backup)
    maintenance(candidate, "archive-verify", backup)
    maintenance(candidate, "archive-restore", backup, recovery)
    maintenance(candidate, "upgrade-preflight", candidate, backup, recovery)
    maintenance(candidate, "config-recovery", backup, recovery, candidate, "local-http")
    recovered_config = dict(line.split("=", 1) for line in (candidate / ".env").read_text().splitlines())
    assert recovered_config["AX_SECRET_SESSION_KEY"] != values["AX_SECRET_SESSION_KEY"]
    with server(candidate):
        assert verify_public(image_url) == image
        verify_public_page(Client())
        verify_site_language(Client())
        verify_navigation_persistence(Client())
        client.request("/admin", 403)  # The original session must not carry over.
        client.action("/login", "SignIn", fields={"email": EMAIL, "password": PASSWORD})
        client.request("/admin", 200)
        settings, _ = client.request("/admin/language", 200)
        assert b"Primeni jezik panela" in settings, "Recovered admin language was not rendered"
        client.request("/setup", 403)
    new_password = "NativeRecovery9!"
    subprocess.run(
        [native_executable(candidate, "legura-maintenance"), "reset-password",
         recovery / "database.sqlite", "--offline"],
        cwd=candidate, input=new_password + "\n", text=True, check=True, timeout=60,
    )
    with server(candidate):
        client.request("/admin", 403)
        client.action("/login", "SignIn", 422, fields={"email": EMAIL, "password": PASSWORD})
        client.action("/login", "SignIn", fields={"email": EMAIL, "password": new_password})
        client.request("/admin", 200)
        assert verify_public(image_url) == image
    assert config.read_bytes() == original_config
    print(f"{sys.platform} native archive passed: setup, published post/image, backup, recovery, and password reset.")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run this smoke with Python assertions enabled")
    if sys.platform == "win32":
        os.environ["PATH"] = str(Path(os.environ["SystemRoot"]) / "System32")
        assert sys.argv[1].endswith(".zip")
    else:
        assert sys.platform == "linux" and os.geteuid() != 0
        assert sys.argv[1].endswith(".tar.gz")
    for tool in ("rustc", "cargo", "cargo-ax", "node", "git", "pwsh"):
        assert shutil.which(tool) is None, f"Unexpected tool in runtime image: {tool}"
    archive = Path(sys.argv[1]).resolve(strict=True)
    checksum = archive.with_name(archive.name + ".sha256").read_text().split()
    with archive.open("rb") as source:
        assert checksum == [file_digest(source, "sha256").hexdigest(), archive.name]
    with TemporaryDirectory(prefix="legura native download ") as directory:
        smoke(archive, Path(directory))
