import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { resolve } from "node:path";
import { randomUUID } from "node:crypto";
import { tmpdir } from "node:os";
import { chromium } from "playwright";

const [baseUrl, mode] = process.argv.slice(2);
const url = new URL(baseUrl);
assert.ok(["127.0.0.1", "localhost"].includes(url.hostname), "Use an isolated local fixture");
assert.ok(["javascript", "native"].includes(mode), "Choose a browser mode");
const setupToken = process.env.AX_SECRET_SETUP_TOKEN;
assert.ok(setupToken, "Fixture owner token is required");
const email = "browser-owner@example.com";
// Exercise setup and subsequent login at the product's minimum length.
const password = randomUUID().replaceAll("-", "").slice(0, 10);
const browser = await chromium.launch();
const context = await browser.newContext({
  javaScriptEnabled: mode === "javascript",
  viewport: { width: 1280, height: 900 },
});
const page = await context.newPage();
if (mode === 'javascript') {
  await context.addInitScript(() => {
    const capture = () => {
      const boundary = document.querySelector('.legura-app');
      if (!boundary) return requestAnimationFrame(capture);
      window.__leguraFirstFrameMode = boundary.dataset.foundryMode;
    };
    requestAnimationFrame(capture);
  });
}
const errors = [];
const responses = [];
let actionRequests = 0;
page.on("request", (request) => {
  if (request.method() === "POST" && new URL(request.url()).pathname === "/__axonyx/action") {
    actionRequests += 1;
  }
});
page.on("response", (response) => {
  const route = new URL(response.url());
  responses.push({ path: route.pathname, status: response.status(), type: response.headers()["content-type"] });
});
page.on("pageerror", (error) => errors.push(error.message));
page.on("console", (message) => {
  // HTTP 422/403 responses are expected validation/access-control evidence.
  if (message.type() === "error" && !message.text().startsWith("Failed to load resource:")) {
    errors.push(message.text());
  }
});
const results = resolve(tmpdir(), "legura-auth-qa", mode);
await mkdir(results, { recursive: true });

async function navigate(path, status = 200) {
  const response = await page.goto(`${baseUrl}${path}`);
  assert.equal(response.status(), status, `Unexpected response for ${path}`);
}

async function submitValidation(button, field, expected) {
  const responsePromise = page.waitForResponse((response) =>
    response.url().includes("/__axonyx/action?") && response.request().method() === "POST"
  );
  await page.getByRole("button", { name: button, exact: true }).focus();
  await page.keyboard.press("Enter");
  const response = await responsePromise;
  assert.equal(response.status(), 422);
  const body = await response.text();
  assert.ok(!body.includes(password) && !body.includes(setupToken), "Response echoed a credential");
  const error = page.locator(`[data-ax-field-error="${field}"]`);
  await error.filter({ hasText: expected }).waitFor({ state: "visible" });
  assert.equal(await error.getAttribute("aria-live"), "polite");
  const input = page.locator(`input[name="${field}"]`);
  assert.equal(await input.getAttribute("aria-invalid"), "true");
  assert.ok((await input.getAttribute("aria-describedby")).split(/\s+/).includes(await error.getAttribute("id")), "Error is not associated with its input");
}

async function submitSuccess(button) {
  await page.getByRole("button", { name: button, exact: true }).focus();
  const mainFrame = page.mainFrame();
  // A redirect can reload the same URL, so matching the current URL is not enough.
  const redirect = page.waitForEvent("framenavigated", { predicate: (frame) => frame === mainFrame });
  const action = page.waitForResponse((response) =>
    response.url().includes("/__axonyx/action?") && response.request().method() === "POST"
  ).then((response) => {
    assert.ok([200, 303].includes(response.status()), `Successful ${button} returned HTTP ${response.status()}`);
  });
  try {
    await Promise.all([action, redirect, page.keyboard.press("Enter")]);
    await page.waitForLoadState("domcontentloaded");
  } catch (cause) {
    throw new Error(`Could not complete "${button}" at ${page.url()}`, { cause });
  }
}

async function focusAppearance(field) {
  return field.evaluate(async node => {
    await Promise.all(node.getAnimations().map(animation => animation.finished.catch(() => {})));
    const css = getComputedStyle(node);
    return { border: css.borderColor, width: css.borderWidth, shadow: css.boxShadow, outline: css.outlineStyle };
  });
}

function assertOnlyBorderChanged(before, after) {
  assert.notEqual(after.border, before.border, "Focus must change the existing border color");
  assert.ok(Number.parseFloat(after.width) > 0, "Focus border must be visible");
  assert.deepEqual(after, { ...before, border: after.border, outline: "none" });
}

async function assertBorderOnlyFocus(field) {
  await field.evaluate(node => node.blur());
  const before = await focusAppearance(field);
  await field.focus();
  assertOnlyBorderChanged(before, await focusAppearance(field));
}

async function checkForm(heading, fields) {
  const appearance = await page.locator('.legura-app').evaluate(node => {
    const css = getComputedStyle(node);
    return { palette: node.dataset.foundry, style: node.dataset.foundryStyle,
      mode: node.dataset.foundryMode, scheme: css.colorScheme, background: css.backgroundColor };
  });
  assert.deepEqual(appearance, { palette: 'silver', style: 'classic', mode: 'light',
    scheme: 'light', background: 'rgb(243, 245, 247)' });
  assert.equal(await page.locator('.legura-app').evaluate(node => {
    const rect = node.getBoundingClientRect();
    return rect.top === 0 && rect.left === 0 && rect.right === innerWidth;
  }), true, 'Application canvas must cover the viewport without dark scaffold gutters');
  const logo = page.locator('.legura-brand img');
  assert.equal(await logo.getAttribute('src'), '/legura-mark.svg');
  assert.equal(await logo.evaluate(node => node.complete && node.naturalWidth > 0), true);
  assert.equal(await page.getByRole("main").count(), 1, "Duplicate main landmarks");
  assert.equal(await page.locator("html").getAttribute("lang"), "en");
  assert.equal(await page.getByRole("heading", { level: 1, name: heading, exact: true }).count(), 1);
  const form = page.getByRole("form", { name: heading, exact: true });
  assert.equal(await form.count(), 1);
  for (const field of fields) {
    const control = page.locator(`#${field}`);
    assert.equal(await control.getAttribute("name"), field);
    assert.equal(await control.evaluate((input) => input.required), true);
    assert.equal(await control.evaluate((input) => input.labels.length), 1);
    const describedBy = await control.getAttribute("aria-describedby");
    for (const id of (describedBy || "").split(/\s+/).filter(Boolean)) {
      assert.equal(await page.locator(`[id="${id}"]`).count(), 1, `Missing or duplicate description ${id}`);
    }
  }
  assert.equal(await page.locator("#email").getAttribute("inputmode"), "email");
  assert.equal(await page.locator("#email").getAttribute("autocomplete"), "username");
  assert.equal(await page.locator("#password").getAttribute("type"), "password");
}

async function checkKeyboardOrder(fields, button) {
  await page.locator(`#${fields[0]}`).focus();
  for (const field of fields.slice(1)) {
    await page.keyboard.press("Tab");
    assert.equal(await page.locator(`#${field}`).evaluate((node) => node === document.activeElement), true, `Tab did not reach ${field}`);
  }
  const submit = page.getByRole("button", { name: button, exact: true });
  const before = await focusAppearance(submit);
  await page.keyboard.press("Tab");
  assert.equal(await submit.evaluate((node) => node === document.activeElement), true);
  assertOnlyBorderChanged(before, await focusAppearance(submit));
}

async function captureMobile(name) {
  for (const width of [320, 390]) {
    await page.setViewportSize({ width, height: 844 });
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `Horizontal overflow at ${width}px`);
    for (const control of await page.locator("form input:not([type=hidden]), form button[type=submit]").all()) {
      assert.ok(await control.evaluate((node) => node.getBoundingClientRect().height >= 44), "Form target is shorter than 44px");
    }
    assert.ok(await page.locator("#email").evaluate((node) => Number.parseFloat(getComputedStyle(node).fontSize) >= 16), "Mobile input text is smaller than 16px");
    await page.screenshot({ path: resolve(results, `${name}-${width}.png`), fullPage: true });
  }
}

async function checkAppearance() {
  const picker = page.getByLabel('Appearance', { exact: true });
  if (mode === 'native') {
    assert.equal(await picker.isVisible(), false, 'No-JS page must not offer an inert picker');
    return;
  }
  await picker.selectOption('dark');
  assert.equal(await page.locator('.legura-app').getAttribute('data-foundry-mode'), 'dark');
  assert.equal(await page.locator('.legura-app').evaluate(node => getComputedStyle(node).colorScheme), 'dark');
  await page.setViewportSize({ width: 390, height: 844 });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'Dark header overflows on mobile');
  assert.ok(await picker.evaluate(node => node.getBoundingClientRect().height >= 44), 'Appearance target is shorter than 44px');
  await page.screenshot({ path: resolve(results, 'setup-dark-390.png'), fullPage: true });
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.reload();
  await page.waitForFunction(() => window.__leguraFirstFrameMode);
  assert.equal(await page.evaluate(() => window.__leguraFirstFrameMode), 'dark', 'Saved dark mode must apply before the first frame');
  assert.equal(await picker.inputValue(), 'dark');
  const other = await context.newPage();
  try {
    await other.goto(`${baseUrl}/setup`);
    await picker.selectOption('light');
    await other.waitForFunction(() => document.querySelector('.legura-app')?.dataset.foundryMode === 'light');
  } finally { await other.close(); }
  await page.reload();
  assert.equal(await picker.inputValue(), 'light');

  const restricted = await browser.newContext();
  try {
    await restricted.addInitScript(() => {
      Storage.prototype.getItem = Storage.prototype.setItem = () => { throw new Error('Storage unavailable'); };
    });
    const isolated = await restricted.newPage();
    const restrictedErrors = [];
    isolated.on('pageerror', error => restrictedErrors.push(error.message));
    await isolated.goto(`${baseUrl}/setup`);
    await isolated.getByLabel('Appearance', { exact: true }).selectOption('dark');
    assert.equal(await isolated.locator('.legura-app').getAttribute('data-foundry-mode'), 'dark');
    assert.deepEqual(restrictedErrors, [], 'Restricted storage must not crash scripts');
  } finally { await restricted.close(); }
}

try {
  await navigate("/admin", 403);
  await navigate("/setup");
  assert.equal(await page.title(), "Legura CMS");
  await page.getByRole("button", { name: "Create installation", exact: true }).waitFor();
  await checkAppearance();
  await checkForm("Create your first administrator", ["siteName", "email", "password", "setupToken", "starter"]);
  assert.equal(await page.locator("#password").getAttribute("autocomplete"), "new-password");
  await page.keyboard.press("Tab");
  const skip = page.getByRole("link", { name: "Skip to content", exact: true });
  assert.equal(await skip.evaluate((node) => node === document.activeElement), true);
  assert.ok(await skip.evaluate((node) => node.getBoundingClientRect().top >= 0), "Focused skip link is offscreen");
  assert.equal(await skip.evaluate((node) => getComputedStyle(node).clipPath), "none", "Focused skip link is clipped");
  await page.keyboard.press("Enter");
  assert.equal(await page.locator("#main-content").evaluate((node) => node === document.activeElement), true);
  await checkKeyboardOrder(["siteName", "email", "password", "setupToken", "starter"], "Create installation");
  const beforeMissing = actionRequests;
  await page.keyboard.press("Enter");
  assert.equal(await page.locator("#siteName").evaluate((node) => node === document.activeElement && node.validity.valueMissing), true);
  assert.equal(actionRequests, beforeMissing, "Empty setup sent a request");
  await captureMobile("setup");
  await page.setViewportSize({ width: 1280, height: 900 });
  assert.ok(!(await page.content()).includes(setupToken), "Owner token exposed in markup");
  await page.screenshot({ path: resolve(results, `setup-${mode}-desktop.png`), fullPage: true });

  await page.getByLabel("Site name", { exact: true }).fill("Browser fixture");
  await page.getByLabel("Administrator email", { exact: true }).fill(email);
  assert.equal(await page.getByLabel("Start with", { exact: true }).inputValue(), "basic");
  await page.getByLabel("Start with", { exact: true }).selectOption("blank");
  const wrongSetupToken = "wrong-setup-token-fixture";
  await page.getByLabel("Password", { exact: true }).fill(password);
  await page.getByLabel("Setup token", { exact: true }).fill(wrongSetupToken);
  await submitValidation("Create installation", "setupToken", "Setup token is incorrect.");
  assert.equal(await page.getByLabel("Start with", { exact: true }).inputValue(), "blank");
  assert.ok(!(await page.content()).includes(wrongSetupToken), "Rejected token was echoed in the form");
  assert.equal(await page.getByLabel("Site name", { exact: true }).inputValue(), "Browser fixture");
  await page.getByLabel("Password", { exact: true }).fill("short");
  await page.getByLabel("Setup token", { exact: true }).fill(setupToken);
  await submitValidation("Create installation", "password", "Use at least 10 characters.");
  assert.equal(await page.getByLabel("Site name", { exact: true }).inputValue(), "Browser fixture");
  assert.equal(await page.getByLabel("Administrator email", { exact: true }).inputValue(), email);
  if (mode === "native") {
    assert.equal(await page.getByLabel("Password", { exact: true }).inputValue(), "");
    assert.equal(await page.getByLabel("Setup token", { exact: true }).inputValue(), "");
  }
  await captureMobile("setup-validation");
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.getByLabel("Password", { exact: true }).fill(password);
  await page.getByLabel("Setup token", { exact: true }).fill(setupToken);
  await submitSuccess("Create installation");
  await page.waitForURL(`${baseUrl}/admin`);
  const blankSite = await context.newPage();
  try {
    await blankSite.goto(baseUrl + "/");
    const navigation = blankSite.getByRole("navigation", { name: "Public navigation", exact: true });
    const homeLink = navigation.getByRole("link", { name: "Home", exact: true });
    assert.equal(await homeLink.getAttribute("href"), "/");
    assert.equal(await navigation.getByRole("link").count(), 1);
    assert.equal(await blankSite.getByRole("navigation", { name: "Footer navigation", exact: true }).count(), 0);
  } finally {
    await blankSite.close();
  }
  await page.locator("p").filter({ hasText: email }).waitFor();
  await page.reload();
  await page.locator("p").filter({ hasText: email }).waitFor();
  const adminNav = page.getByRole('navigation', { name: 'Administration', exact: true });
  assert.equal(await adminNav.locator('svg.ax-icon--admin[aria-hidden="true"]').count(), 13);
  await adminNav.getByRole("link", { name: "Manage posts", exact: true }).waitFor();
  assert.equal(await adminNav.locator('[data-active="true"]').getAttribute('href'), '/admin');
  const bricktoryEnabled = process.env.LEGURA_BRICKTORY === "1";
  const bricktory = adminNav.getByRole("link", { name: "Bricktory", exact: true });
  assert.equal(await bricktory.count(), bricktoryEnabled ? 1 : 0);
  if (bricktoryEnabled) {
    const anonymous = await fetch(baseUrl + "/admin/bricktory", { redirect: "manual" });
    assert.equal(anonymous.status, 403);
    assert.equal(await bricktory.locator('svg[aria-hidden="true"]').count(), 1);
    await bricktory.click();
    await page.getByRole("heading", { name: "Bricktory", level: 1 }).waitFor();
    assert.equal(await bricktory.getAttribute("aria-current"), "true");
    if (mode === "javascript") {
      const add = page.getByText("+ Add block", { exact: true });
      const preview = page.locator('[data-bricktory="preview"]');
      const blocks = page.getByRole("list", { name: "Page blocks" });
      await add.click();
      await page.getByRole("button", { name: "Heading", exact: true }).click();
      await assertBorderOnlyFocus(page.getByRole("textbox", { name: "Heading 1" }));
      await page.getByRole("textbox", { name: "Heading 1" }).fill("About Legura");
      await add.click();
      await page.getByRole("button", { name: "Text", exact: true }).click();
      await assertBorderOnlyFocus(page.getByRole("textbox", { name: "Text 2" }));
      await page.getByRole("textbox", { name: "Text 2" }).fill("<strong>Plain text</strong>");
      assert.equal(await preview.locator("strong").count(), 0);
      await blocks.getByRole("listitem").nth(1).getByRole("button", { name: "Move up" }).click();
      assert.deepEqual(await preview.locator("h3, p:not([hidden])").allTextContents(),
        ["<strong>Plain text</strong>", "About Legura"]);
      await blocks.getByRole("listitem").first().getByRole("button", { name: "Remove" }).click();
      assert.deepEqual(await preview.locator("h3, p:not([hidden])").allTextContents(), ["About Legura"]);
      await page.reload();
      await preview.getByText("Add a heading or text block to start.").waitFor();
      assert.equal(await blocks.getByRole("listitem").count(), 0);
    }
    await page.getByRole("link", { name: "Back to Pages" }).click();
    await page.waitForURL(baseUrl + "/admin/pages");
    await bricktory.waitFor();
    if (mode === "javascript") {
      await page.getByRole("link", { name: "New page", exact: true }).click();
      await page.getByLabel("Title", { exact: true }).fill("Bricktory proof");
      await page.getByLabel("Content", { exact: true }).fill("Original public body");
      await page.getByLabel("URL slug", { exact: true }).fill("bricktory-proof");
      await submitSuccess("Save draft");
      await page.waitForURL(baseUrl + "/admin/pages");
      const editPage = page.getByRole("link", { name: "Bricktory proof", exact: true });
      const editPath = await editPage.getAttribute("href");
      assert.match(editPath, /^\/admin\/pages\/[^/]+\/edit$/);
      await editPage.click();
      await page.waitForURL(baseUrl + editPath);
      await bricktory.waitFor();
      const editWithBricktory = page.getByRole("link", { name: "Edit with Bricktory", exact: true });
      assert.equal(await editWithBricktory.getAttribute("href"), editPath.replace(/^\/admin\/pages\/(.+)\/edit$/, "/admin/bricktory/$1"));
      await assertBorderOnlyFocus(page.getByLabel("Status", { exact: true }));
      await page.getByLabel("Status", { exact: true }).selectOption("published");
      await submitSuccess("Save changes");
      await page.goto(baseUrl + "/admin/pages");
      await page.getByRole("link", { name: "Edit with Bricktory: Bricktory proof", exact: true }).click();
      await page.getByText("+ Add block", { exact: true }).click();
      await page.getByRole("button", { name: "Heading", exact: true }).click();
      await page.getByRole("textbox", { name: "Heading 1" }).fill("Private <draft>");
      await submitSuccess("Save draft");
      await page.waitForURL((location) => location.searchParams.has("saved"));
      await page.reload();
      assert.equal(await page.getByRole("textbox", { name: "Heading 1" }).inputValue(), "Private <draft>");
      const anonymousDraft = await fetch(page.url(), { redirect: "manual" });
      assert.equal(anonymousDraft.status, 403);
      const publicPage = await fetch(baseUrl + "/pages/bricktory-proof");
      assert.equal(publicPage.status, 200);
      const publicHtml = await publicPage.text();
      assert.ok(publicHtml.includes("Original public body"));
      assert.ok(!publicHtml.includes("Private &lt;draft&gt;") && !publicHtml.includes("Private <draft>"));
      const layoutUrl = new URL(page.url()).pathname;
      await submitSuccess("Publish layout");
      await page.waitForURL(location => location.searchParams.has("published"));
      const readPublicLayout = async (path, expectedText, absentText) => {
        const response = await fetch(baseUrl + path);
        assert.equal(response.status, 200);
        const html = await response.text();
        assert.match(html, /data-bricktory-layout="published"/);
        assert.ok(html.includes(expectedText), `Missing layout text at ${path}`);
        assert.ok(!html.includes(absentText), `Private or obsolete text appeared at ${path}`);
        assert.ok(!html.includes("/bricktory/editor.js"), "Public layout loaded the editor");
      };
      await readPublicLayout("/pages/bricktory-proof", "Private &lt;draft&gt;", "Original public body");
      await page.getByRole("textbox", { name: "Heading 1" }).fill("Second layout");
      assert.equal(await page.getByRole("button", { name: "Publish layout", exact: true }).isDisabled(), true);
      await submitSuccess("Save draft");
      await page.waitForURL(location => location.searchParams.has("saved"));
      await readPublicLayout("/pages/bricktory-proof", "Private &lt;draft&gt;", "Second layout");
      await submitSuccess("Publish layout");
      await page.waitForURL(location => location.searchParams.has("published"));
      await readPublicLayout("/pages/bricktory-proof", "Second layout", "Private &lt;draft&gt;");
      await page.goto(baseUrl + editPath);
      assert.equal(await page.getByLabel("Content", { exact: true }).inputValue(), "Original public body");
      await page.goto(baseUrl + "/admin/appearance/customize");
      await page.locator("#homepage-page").selectOption({ label: "Bricktory proof" });
      await submitSuccess("Save homepage");
      await readPublicLayout("/", "Second layout", "Original public body");
      await page.goto(baseUrl + "/admin/appearance/customize");
      await page.locator("#homepage-page").selectOption("");
      await submitSuccess("Save homepage");
      await page.goto(baseUrl + layoutUrl);
      await bricktory.click();
      await page.getByRole("link", { name: "New page with Bricktory", exact: true }).click();
      await page.getByLabel("Title", { exact: true }).fill("New Bricktory page");
      await page.getByLabel("URL slug", { exact: true }).fill("bricktory-proof");
      await submitValidation("Create Bricktory draft", "slug", "This page URL is already in use.");
      await page.getByLabel("URL slug", { exact: true }).fill("bricktory-fresh");
      assert.equal(await page.getByLabel("Content", { exact: true }).count(), 0);
      await submitSuccess("Create Bricktory draft");
      await page.waitForURL((location) => /^\/admin\/bricktory\/[^/]+$/.test(location.pathname));
      await page.getByRole("heading", { name: "New Bricktory page", level: 1 }).waitFor();
      await page.getByText("+ Add block", { exact: true }).waitFor();
      assert.equal(await page.getByRole("list", { name: "Page blocks" }).getByRole("listitem").count(), 0);
      const unpublishedPage = await fetch(baseUrl + "/pages/bricktory-fresh");
      assert.equal(unpublishedPage.status, 404);
      await page.getByRole("link", { name: "Back to Pages" }).click();
      await page.getByRole("link", { name: "Edit with Bricktory: New Bricktory page", exact: true }).waitFor();
      const table = page.getByRole("table", { name: "Site pages" });
      const rows = table.locator("tbody tr");
      assert.equal(await rows.count(), 2);
      assert.notEqual(
        await rows.nth(0).evaluate((row) => getComputedStyle(row).backgroundColor),
        await rows.nth(1).evaluate((row) => getComputedStyle(row).backgroundColor),
        "Even Pages rows should visibly differ from odd rows",
      );
      const draftRow = table.getByRole("row").filter({ has: page.getByRole("rowheader", { name: /New Bricktory page/ }) });
      assert.equal(await draftRow.getByRole("cell", { name: "draft", exact: true }).count(), 1);
      await draftRow.getByRole("link", { name: "Edit page: New Bricktory page", exact: true }).click();
      await submitSuccess("Move to Trash");
      await page.waitForURL(baseUrl + "/admin/pages?status=trash");
      const trashRow = page.getByRole("table", { name: "Page Trash" }).getByRole("row").filter({ hasText: "New Bricktory page" });
      await trashRow.getByRole("link", { name: "Delete permanently", exact: true }).waitFor();
      await submitSuccess("Restore as draft");
      await page.waitForURL(baseUrl + "/admin/pages?status=trash");
      await page.getByRole("heading", { name: "Trash is empty" }).waitFor();
      await page.goto(baseUrl + "/admin/navigation");
      await page.getByLabel("Menu name", { exact: true }).fill("Workspace proof");
      await submitSuccess("Create menu");
      const chooseMenu = page.getByRole("form", { name: "Choose a menu" });
      await chooseMenu.getByLabel("Menu to edit").selectOption({ label: "Workspace proof" });
      await chooseMenu.getByRole("button", { name: "Open menu", exact: true }).click();
      const previewNavigation = page.getByRole("navigation", { name: "Saved menu preview links" });
      await page.getByLabel("Built-in link", { exact: true }).selectOption("home");
      await page.locator("#navigation-route-position").fill("10");
      await submitSuccess("Add built-in link");
      await previewNavigation.getByRole("link", { name: "Home", exact: true }).waitFor();
      await page.getByLabel("Page", { exact: true }).selectOption({ label: "Bricktory proof" });
      await submitSuccess("Add page");
      await previewNavigation.getByRole("link", { name: "Bricktory proof", exact: true }).waitFor();
      assert.deepEqual(await previewNavigation.getByRole("link").allTextContents(), ["Home", "Bricktory proof"]);
      const homeItem = page.locator(".legura-navigation-item").filter({ hasText: "Home" });
      await homeItem.locator("summary").click();
      await homeItem.getByLabel("Visibility").selectOption("0");
      await submitSuccess("Save link");
      await homeItem.locator("summary").getByText("Hidden", { exact: true }).waitFor();
      assert.equal(await previewNavigation.getByRole("link", { name: "Home", exact: true }).count(), 0);
      await page.setViewportSize({ width: 390, height: 844 });
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "Navigation workspace overflows on mobile");
      await page.setViewportSize({ width: 1280, height: 900 });
    }
    await adminNav.getByRole("link", { name: "Overview" }).click();
    await page.waitForURL(baseUrl + "/admin");
  } else {
    const disabled = await context.request.get(baseUrl + "/admin/bricktory", { maxRedirects: 0 });
    assert.equal(disabled.status(), 404);
  }
  const sidebarBrand = page.locator('.legura-sidebar-brand');
  assert.equal(await sidebarBrand.getAttribute('href'), '/');
  assert.equal(await sidebarBrand.locator('img').getAttribute('src'), '/legura-mark.svg');
  assert.equal(await page.locator('.legura-header > .legura-brand').isVisible(), false);
  const headerEdges = await page.evaluate(() => ({
    content: document.querySelector('.legura-header').getBoundingClientRect().bottom + window.scrollY,
    sidebar: document.querySelector('.ax-layout-sidebar__header').getBoundingClientRect().bottom,
  }));
  assert.ok(Math.abs(headerEdges.content - headerEdges.sidebar) <= 1,
    `Desktop header dividers must align: ${JSON.stringify(headerEdges)}`);
  assert.equal(await page.getByRole('main').count(), 1, 'Admin shell must not add a second main landmark');
  const session = (await context.cookies()).filter((cookie) => cookie.httpOnly);
  assert.ok(session.length > 0, "No private session cookie after setup");

  for (const [name, path, heading] of [
    ["Profile", "/admin/profile", "Profile"],
    ["Settings", "/admin/settings", "Settings"],
    ["Media", "/admin/media", "Media library"],
  ]) {
    await adminNav.getByRole("link", { name, exact: true }).click();
    await page.waitForURL(baseUrl + path);
    await page.getByRole("heading", { name: heading, exact: true, level: 1 }).waitFor();
    const selected = adminNav.locator('[data-active="true"]');
    assert.equal(await bricktory.count(), Number(bricktoryEnabled), `Bricktory visibility on ${path}`);
    assert.equal(await selected.count(), 1);
    assert.equal(await selected.getAttribute("href"), path);
    assert.equal(await selected.getAttribute("aria-current"), "true");
    if (name === "Profile") await page.getByText(email, { exact: true }).waitFor();
    if (name === "Settings") await page.getByRole("link", { name: "Open Appearance" }).waitFor();
    if (name === "Media") {
      await page.getByRole("heading", { name: "Media storage is not configured" }).waitFor();
      assert.equal(await page.locator('input[type="file"]').count(), 0);
    }
    await page.setViewportSize({ width: 390, height: 844 });
    assert.ok(await adminNav.isVisible(), `Mobile navigation unavailable on ${path}`);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `Mobile overflow on ${path}`);
    await page.setViewportSize({ width: 1280, height: 900 });
  }
  await navigate("/admin/appearance");
  await page.getByRole("heading", { name: "Public themes", level: 1 }).waitFor();
  const themeCards = page.locator(".legura-theme-choices .ax-card");
  const activeBadge = themeCards.locator(".legura-theme-card__header .ax-badge");
  assert.equal(await activeBadge.count(), 1);
  assert.equal(await activeBadge.evaluate((node) => node.closest(".ax-card").querySelector("h2").textContent), "Classic");
  const previews = page.locator(".legura-theme-preview");
  const samples = await previews.evaluateAll((nodes) => nodes.map((node) => ({
    finish: node.dataset.foundryStyle,
    background: getComputedStyle(node).backgroundColor,
    stories: node.querySelectorAll(".legura-theme-preview__story").length,
  })));
  assert.deepEqual(samples.map(({ finish, stories }) => [finish, stories]), [
    ["classic", 1], ["alloy", 2], ["legura", 1],
  ]);
  assert.equal(samples[2].background, "rgb(245, 242, 235)", "Legura preview did not get its paper background");
  assert.notEqual(samples[0].background, samples[2].background);
  for (const width of [1280, 390]) {
    await page.setViewportSize({ width, height: 900 });
    assert.ok(await previews.evaluateAll((nodes) => nodes.every((node) => {
      const rect = node.getBoundingClientRect();
      return rect.width > 0 && rect.left >= 0 && rect.right <= innerWidth && node.scrollWidth <= node.clientWidth;
    })), `Theme previews overflow at ${width}px`);
    await page.locator(".legura-theme-choices").screenshot({ path: resolve(results, `theme-previews-${width}.png`) });
  }
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.getByRole("link", { name: "Customize", exact: true }).click();
  await page.waitForURL(baseUrl + "/admin/appearance/customize");
  assert.equal(await page.getByLabel("Your homepage displays").inputValue(), "");
  const savedPreview = page.getByRole("complementary", { name: "Saved preview" });
  const previewSample = savedPreview.locator(".legura-theme-preview");
  assert.equal(await previewSample.getAttribute("data-foundry-style"), "classic");
  assert.equal(await previewSample.getAttribute("data-foundry-mode"), "light");
  assert.equal(await previewSample.locator(".legura-theme-preview__headline").textContent(), "Latest posts");
  for (const width of [1280, 390]) {
    await page.setViewportSize({ width, height: 900 });
    assert.ok(await previewSample.evaluate((node) => {
      const rect = node.getBoundingClientRect();
      return rect.left >= 0 && rect.right <= innerWidth && node.scrollWidth <= node.clientWidth;
    }), `Saved preview overflows at ${width}px`);
  }
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.getByLabel("Site Title", { exact: true }).fill("Customized journal");
  await page.getByLabel("Tagline", { exact: true }).fill("Notes from the workshop");
  await page.getByLabel("Site Icon fallback path", { exact: true }).fill("/legura-mark.svg");
  await submitSuccess("Save site identity");
  await previewSample.getByText("Customized journal", { exact: true }).waitFor({ state: "attached" });
  assert.equal(await previewSample.locator(".legura-theme-preview__tagline").textContent(), "Notes from the workshop");
  assert.equal(await previewSample.locator("img").getAttribute("src"), "/legura-mark.svg");
  await page.locator("#public-color-mode").selectOption("dark");
  assert.equal(await previewSample.getAttribute("data-foundry-mode"), "light");
  await submitSuccess("Save color mode");
  await previewSample.and(page.locator('[data-foundry-mode="dark"]')).waitFor();
  assert.equal(await page.locator("#public-color-mode").inputValue(), "dark");
  await page.locator("#public-palette").selectOption("gold");
  await submitSuccess("Save palette");
  await previewSample.and(page.locator('[data-foundry="gold"]')).waitFor();
  await page.getByRole("link", { name: "Back to themes", exact: true }).click();
  await page.waitForURL(baseUrl + "/admin/appearance");
  await previews.and(page.locator('[data-foundry="gold"]')).last().waitFor();
  assert.deepEqual(await previews.evaluateAll((nodes) => nodes.map((node) => [
    node.dataset.foundry, getComputedStyle(node).colorScheme,
  ])), Array.from({ length: 3 }, () => ["gold", "dark"]));
  assert.equal(await page.locator(".legura-app").getAttribute("data-foundry-mode"), "light");
  await page.locator(".legura-theme-choices").screenshot({ path: resolve(results, "theme-previews-dark-gold.png") });
  await submitSuccess("Activate Legura");
  await themeCards.filter({ has: page.getByRole("heading", { name: "Legura", exact: true }) })
    .locator(".legura-theme-card__header").getByText("Active theme", { exact: true }).waitFor();
  assert.equal(await activeBadge.count(), 1);
  await navigate("/");
  await page.locator('.legura-public[data-foundry-style="legura"][data-foundry-mode="dark"][data-foundry="gold"]').waitFor();
  await page.getByRole("heading", { name: "Customized journal", level: 1 }).waitFor();
  await page.getByText("Notes from the workshop", { exact: true }).first().waitFor();
  await navigate("/admin/appearance");
  await adminNav.getByRole("link", { name: "Overview", exact: true }).click();
  await page.waitForURL(baseUrl + "/admin");
  await page.setViewportSize({ width: 390, height: 844 });
  const navigationToggle = page.getByRole('button', { name: 'Administration navigation', exact: true });
  if (mode === 'javascript') {
    await navigationToggle.click();
    assert.equal(await navigationToggle.getAttribute('aria-expanded'), 'false');
    assert.equal(await adminNav.isVisible(), false);
    await navigationToggle.click();
    assert.equal(await navigationToggle.getAttribute('aria-expanded'), 'true');
    assert.equal(await adminNav.isVisible(), true);
  } else {
    assert.equal(await navigationToggle.isVisible(), false, 'No-JS navigation must not have an inert toggle');
    assert.equal(await adminNav.isVisible(), true);
  }
  if (mode === "javascript") {
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "Mobile horizontal overflow");
  }
  await page.getByRole("button", { name: "Sign out", exact: true }).waitFor({ state: "visible" });
  await page.screenshot({ path: resolve(results, `admin-${mode}-mobile.png`), fullPage: true });
  await submitSuccess("Sign out");
  await page.waitForURL(`${baseUrl}/login`);
  await navigate("/admin", 403);
  await navigate("/admin/profile", 403);
  await navigate("/admin/settings", 403);
  await navigate("/admin/media", 403);
  await navigate("/setup", 403);
  await navigate("/login");
  await checkForm("Sign in to Legura", ["email", "password"]);
  assert.equal(await page.locator("#password").getAttribute("autocomplete"), "current-password");
  const signIn = page.getByRole("button", { name: "Sign in", exact: true });
  const loginEmail = page.getByLabel("Email", { exact: true });
  const beforeMissingLogin = actionRequests;
  await signIn.focus();
  await page.keyboard.press("Enter");
  // Observe requests through the next browser round trip, not just key dispatch.
  await loginEmail.focus();
  assert.equal(actionRequests, beforeMissingLogin, "Empty login sent a request");
  await loginEmail.fill("not-an-email");
  await page.getByLabel("Password", { exact: true }).fill("wrong-password");
  const beforeBadEmail = actionRequests;
  await signIn.focus();
  await page.keyboard.press("Enter");
  await loginEmail.focus();
  assert.equal(actionRequests, beforeBadEmail, "Malformed login email sent a request");
  await loginEmail.fill(email);
  await page.getByLabel("Password", { exact: true }).fill("wrong-password");
  await submitValidation("Sign in", "email", "Email or password is incorrect.");
  assert.equal(await loginEmail.inputValue(), email);
  await page.getByLabel("Password", { exact: true }).fill(password);
  await submitSuccess("Sign in");
  await page.waitForURL(`${baseUrl}/admin`);
  await page.locator("p").filter({ hasText: email }).waitFor();
  assert.deepEqual(errors, [], "Unexpected browser errors");
  console.log(`Legura browser auth passed (${mode}): keyboard setup, login HTTP checks, linked validation, skip navigation, 320/390px forms, private session, reload and logout.`);
  console.log(`QA screenshots: ${results}`);
} catch (error) {
  console.error({ mode, path: page.url(), responses: responses.slice(-20), errors });
  throw error;
} finally {
  await context.close();
  await browser.close();
}
