use super::profile::ProfileContext;
use aegis::BrowserPage;
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn wait_for(
    page: &BrowserPage,
    script: &str,
    values: &[&str],
) -> Result<(), Box<dyn std::error::Error>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let args: Vec<_> = values.iter().map(|value| (*value).into()).collect();
    while page.evaluate(script, &args).map_err(|error| {
        format!(
            "Spark browser condition failed at {:?}: {script}: {error}",
            page.current_url()
        )
    })? != true
    {
        if Instant::now() >= deadline {
            return Err(format!("Spark browser condition timed out: {script}").into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

fn toggle(
    owner: &BrowserPage,
    base: &str,
    enabled: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    owner.try_goto(&format!("{base}/admin/plugins"))?;
    wait_for(
        owner,
        "return !!document.querySelector('[data-plugin-id=spark] form')",
        &[],
    )?;
    let state = if enabled { "true" } else { "false" };
    if owner.evaluate(
        "return document.querySelector('[data-plugin-id=spark]')?.dataset.active",
        &[],
    )? != state
    {
        owner.try_click("[data-plugin-id=spark] form button[type=submit]")?;
    }
    wait_for(
        owner,
        "return document.querySelector('[data-plugin-id=spark]')?.dataset.active === arguments[0]",
        &[state],
    )
}

pub(super) fn check_spark(
    owner: &BrowserPage,
    mode: &str,
    screenshots: &Path,
    context: &ProfileContext<'_>,
    image: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut reader = BrowserPage::connect(context.endpoint, context.options.clone())?;
    let result = exercise(
        owner,
        &mut reader,
        mode,
        screenshots,
        context.base_url,
        image,
    );
    let reader_url = result.is_err().then(|| reader.current_url());
    let closed = reader.close();
    result.map_err(|error| {
        format!(
            "{error}; owner at {:?}, reader at {:?}",
            owner.current_url(),
            reader_url
        )
    })?;
    closed?;
    Ok(())
}

fn exercise(
    owner: &BrowserPage,
    reader: &mut BrowserPage,
    mode: &str,
    screenshots: &Path,
    base: &str,
    image: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    owner.set_viewport(1280, 900)?;
    owner.try_goto(&format!("{base}/admin/settings"))?;
    if owner.evaluate(
        "return document.querySelector('#site_address')?.getAttribute('value')",
        &[],
    )? != base
    {
        owner.clear_text("#site_address")?;
        owner.type_text("#site_address", base)?;
        owner.try_click("form[action*='name=SaveSiteContact'] button[type=submit]")?;
    }
    wait_for(
        owner,
        "return document.querySelector('#site_address')?.getAttribute('value') === arguments[0]",
        &[base],
    )?;
    toggle(owner, base, true)?;

    owner.try_goto(&format!("{base}/admin/posts"))?;
    owner.try_click("a.legura-post-title")?;
    let edit = owner.current_url()?;
    owner.try_click("a[href^='/admin/seo/posts/']")?;
    wait_for(owner, "return location.pathname.startsWith('/admin/seo/posts/') && !!document.querySelector('#seo-title')", &[])?;
    let seo = owner.current_url()?;
    let title = format!("<Spark> & \"{mode}\"");
    let description = format!("Saved & escaped {mode} description");

    // Bypass only the input length constraint to exercise server-side rejection.
    owner.evaluate(
        "document.querySelector('#seo-title').removeAttribute('maxlength');",
        &[],
    )?;
    owner.clear_text("#seo-title")?;
    owner.type_text("#seo-title", &"x".repeat(161))?;
    owner.clear_text("#seo-description")?;
    owner.type_text("#seo-description", &description)?;
    owner.try_click("form[action*='name=SaveSparkSettings'] button[type=submit]")?;
    wait_for(owner, "return document.querySelector('[data-ax-field-error=title]')?.textContent.includes('at most 160')", &[])?;
    assert_eq!(
        owner.evaluate(
            "return document.querySelector('#seo-description').value",
            &[]
        )?,
        description
    );
    owner.clear_text("#seo-title")?;
    owner.type_text("#seo-title", &title)?;
    owner.try_click("#seo-noindex option[value='1']")?;
    owner.try_click("form[action*='name=SaveSparkSettings'] button[type=submit]")?;
    wait_for(owner, "return document.querySelector('#seo-title')?.getAttribute('value') === arguments[0] && document.querySelector('#seo-noindex option[value=\"1\"]')?.hasAttribute('selected')", &[&title])?;
    for width in [320, 390] {
        owner.set_viewport(width, 844)?;
        assert_eq!(
            owner.evaluate(
                "return document.documentElement.scrollWidth <= innerWidth",
                &[]
            )?,
            true,
            "Spark form overflows at {width}px"
        );
        std::fs::write(
            screenshots.join(format!("spark-{width}.png")),
            owner.full_page_png()?,
        )?;
    }
    owner.set_viewport(1280, 900)?;
    let public = format!("{base}/posts/aegis-table-draft");
    let (image_picker, image_id) = select_featured_image(owner, base, &edit, image)?;
    let image_url = format!("{base}/api/post-images/aegis-table-draft/{image_id}");
    expect_status(reader, &image_url, 404)?;
    expect_status(reader, &format!("{base}/api/media/{image_id}"), 403)?;
    reader.try_goto(&public)?;
    assert_eq!(
        reader.evaluate(
            "return performance.getEntriesByType('navigation')[0]?.responseStatus",
            &[]
        )?,
        404
    );
    reader.try_goto(&seo)?;
    assert_eq!(
        reader.evaluate(
            "return performance.getEntriesByType('navigation')[0]?.responseStatus",
            &[]
        )?,
        403
    );

    owner.try_goto(&edit)?;
    owner.try_click("#status option[value=published]")?;
    owner.try_click("form[action*='name=UpdatePost'] button[type=submit]")?;
    wait_for(owner, "return document.querySelector('#status option[value=published]')?.hasAttribute('selected')", &[])?;
    reader.try_goto(&format!("{public}?tracking=ignored"))?;
    assert_eq!(reader.evaluate("return document.title", &[])?, title);
    assert_eq!(
        reader.evaluate(
            "return document.querySelector('meta[property=\"og:title\"]').content",
            &[]
        )?,
        title
    );
    assert_eq!(
        reader.evaluate(
            "return document.querySelector('meta[property=\"og:description\"]').content",
            &[]
        )?,
        description
    );
    assert_eq!(
        reader.evaluate(
            "return document.querySelector('meta[property=\"og:url\"]').content",
            &[]
        )?,
        public
    );
    assert_eq!(
        reader.evaluate(
            "return document.querySelectorAll('meta[property=\"og:title\"]').length",
            &[]
        )?,
        1
    );
    assert_eq!(
        reader.evaluate(
            "return document.querySelector('meta[name=robots]').content",
            &[]
        )?,
        "noindex, follow"
    );
    reader.expect_text("Aegis table draft");
    check_sharing_image(reader, Some(&image_url))?;
    check_sitemap(reader, base, &public, false)?;

    owner.try_goto(&seo)?;
    owner.try_click("#seo-noindex option[value='0']")?;
    owner.try_click("form[action*='name=SaveSparkSettings'] button[type=submit]")?;
    wait_for(owner, "return document.querySelector('#seo-noindex option[value=\"0\"]')?.hasAttribute('selected')", &[])?;
    check_sitemap(reader, base, &public, true)?;
    owner.try_goto(&image_picker)?;
    owner.try_click("form[action*='name=RemovePostImage'] button[type=submit]")?;
    wait_for(owner, "return !document.querySelector('[data-post-image-preview]') && !!document.querySelector('form[action*=\"name=SetPostImage\"]')", &[])?;
    reader.try_goto(&public)?;
    check_sharing_image(reader, None)?;
    expect_status(reader, &image_url, 404)?;

    check_page_editor(owner, reader, base, mode)?;
    toggle(owner, base, false)?;
    reader.try_goto(&public)?;
    assert_eq!(
        reader.evaluate(
            "return document.querySelectorAll('meta[property^=\"og:\"]').length",
            &[]
        )?,
        0
    );
    reader.try_goto(&format!("{base}/sitemap.xml"))?;
    assert_eq!(
        reader.evaluate(
            "return performance.getEntriesByType('navigation')[0]?.responseStatus",
            &[]
        )?,
        404
    );
    toggle(owner, base, true)?;
    owner.try_goto(&seo)?;
    assert_eq!(
        owner.evaluate("return document.querySelector('#seo-title').value", &[])?,
        title
    );
    assert_eq!(
        owner.evaluate(
            "return document.querySelector('#seo-description').value",
            &[]
        )?,
        description
    );

    owner.try_goto(&edit)?;
    owner.try_click("#status option[value=draft]")?;
    owner.try_click("form[action*='name=UpdatePost'] button[type=submit]")?;
    wait_for(
        owner,
        "return document.querySelector('#status option[value=draft]')?.hasAttribute('selected')",
        &[],
    )?;
    reader.try_goto(&public)?;
    assert_eq!(
        reader.evaluate(
            "return performance.getEntriesByType('navigation')[0]?.responseStatus",
            &[]
        )?,
        404
    );
    check_sitemap(reader, base, &public, false)?;
    toggle(owner, base, false)?;
    println!("Aegis: Spark post and page editors, featured-image sharing and revocation, sitemap and disable/re-enable passed ({mode})");
    Ok(())
}

fn select_featured_image(
    owner: &BrowserPage,
    base: &str,
    edit: &str,
    image: &Path,
) -> Result<(String, String), Box<dyn std::error::Error>> {
    owner.try_goto(&format!("{base}/admin/media"))?;
    const COUNT: &str = "return document.querySelectorAll('[data-media-id]').length";
    let before = owner
        .evaluate(COUNT, &[])?
        .as_u64()
        .ok_or("missing media count")?;
    assert!(image.is_file(), "missing local image fixture");
    owner.type_text(
        "#media-image",
        image.to_str().ok_or("invalid image fixture path")?,
    )?;
    owner.try_click("form[action*='name=UploadLibraryImageAndReturn'] button[type=submit]")?;
    wait_for(
        owner,
        "return document.querySelectorAll('[data-media-id]').length === Number(arguments[0]) + 1",
        &[&before.to_string()],
    )?;
    let id = owner.evaluate(
        "return document.querySelector('[data-media-id]').dataset.mediaId",
        &[],
    )?;
    let id = id.as_str().ok_or("missing uploaded image id")?;
    assert!(
        id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid image id"
    );
    owner.try_goto(edit)?;
    owner.try_click("a[href$='/image']")?;
    let picker = owner.current_url()?;
    owner.try_click(&format!(".legura-image-choice input[value='{id}']"))?;
    owner.type_text("#chosen-image-alt", "Spark sharing fixture")?;
    owner.try_click("form[action*='name=SetPostImage'] button[type=submit]")?;
    wait_for(owner, "return document.querySelector('[data-post-image-preview]')?.getAttribute('src') === '/api/media/' + arguments[0]", &[id])?;
    Ok((picker, id.into()))
}

fn check_sharing_image(
    reader: &BrowserPage,
    image: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let expected = image.unwrap_or("");
    assert_eq!(
        reader.evaluate(
            "return document.querySelector('meta[name=\"twitter:card\"]')?.content",
            &[]
        )?,
        if image.is_some() {
            "summary_large_image"
        } else {
            "summary"
        },
    );
    for selector in ["meta[property='og:image']", "meta[name='twitter:image']"] {
        assert_eq!(
            reader.evaluate("return Array.from(document.head.querySelectorAll(arguments[0]), tag => tag.content).join(' ')", &[selector.into()])?,
            expected,
            "{selector} should use only the current public image",
        );
    }
    if let Some(url) = image {
        wait_for(reader, "return [...document.images].some(image => image.src === arguments[0] && image.complete && image.naturalWidth > 0)", &[url])?;
    }
    Ok(())
}

fn expect_status(
    reader: &BrowserPage,
    url: &str,
    status: u16,
) -> Result<(), Box<dyn std::error::Error>> {
    reader.try_goto(url)?;
    assert_eq!(
        reader.evaluate(
            "return performance.getEntriesByType('navigation')[0]?.responseStatus",
            &[]
        )?,
        status,
        "{url}"
    );
    Ok(())
}

fn check_page_editor(
    owner: &BrowserPage,
    reader: &mut BrowserPage,
    base: &str,
    mode: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let slug = format!("spark-page-{mode}");
    let public = format!("{base}/pages/{slug}");
    let heading = format!("Original Spark page heading ({mode})");
    let edit_link = format!("a[aria-label='Edit page: {heading}']");
    let title = format!("Page <Spark> & \"{mode}\"");
    let description = format!("Saved page & {mode} description");
    owner.try_goto(&format!("{base}/admin/pages/new"))?;
    owner.type_text("#title", &heading)?;
    owner.type_text("#body", "Original Spark page copy")?;
    owner.type_text("#slug", &slug)?;
    owner.try_click("form[action*='name=CreatePage'] button[type=submit]")?;
    wait_for(
        owner,
        "return location.pathname === '/admin/pages' && !!document.querySelector(arguments[0])",
        &[&edit_link],
    )?;
    owner.try_click(&edit_link)?;
    wait_for(
        owner,
        "return !!document.querySelector('form[action*=\"name=UpdatePage\"]')",
        &[],
    )?;
    let edit = owner.current_url()?;
    owner.try_click("a[href^='/admin/seo/pages/']")?;
    let seo = owner.current_url()?;
    owner.type_text("#seo-title", &title)?;
    owner.type_text("#seo-description", &description)?;
    owner.try_click("#seo-noindex option[value='1']")?;
    owner.try_click("form[action*='name=SaveSparkSettings'] button[type=submit]")?;
    wait_for(owner, "return document.querySelector('#seo-title')?.getAttribute('value') === arguments[0] && document.querySelector('#seo-description')?.getAttribute('value') === arguments[1] && document.querySelector('#seo-noindex option[value=\"1\"]')?.hasAttribute('selected')", &[&title, &description])?;
    expect_status(reader, &seo, 403)?;
    expect_status(reader, &public, 404)?;
    owner.try_click("a[href^='/admin/pages/'][href$='/edit']")?;
    assert_eq!(owner.current_url()?, edit);
    owner.try_click("#status option[value=published]")?;
    owner.try_click("form[action*='name=UpdatePage'] button[type=submit]")?;
    wait_for(owner, "return document.querySelector('#status option[value=published]')?.hasAttribute('selected')", &[])?;
    reader.try_goto(&format!("{public}?tracking=ignored"))?;
    assert_eq!(
        reader.evaluate(
            "return document.querySelector('h1')?.textContent.trim()",
            &[]
        )?,
        heading
    );
    reader.expect_text("Original Spark page copy");
    assert_eq!(reader.evaluate("return document.title", &[])?, title);
    for (selector, expected) in [
        ("meta[property='og:title']", title.as_str()),
        ("meta[property='og:description']", description.as_str()),
        ("meta[property='og:url']", public.as_str()),
        ("meta[property='og:type']", "website"),
        ("meta[name='robots']", "noindex, follow"),
    ] {
        assert_eq!(
            reader.evaluate(
                "return document.head.querySelector(arguments[0])?.content",
                &[selector.into()]
            )?,
            expected,
            "{selector}"
        );
    }
    check_sharing_image(reader, None)?;
    check_sitemap(reader, base, &public, false)?;
    owner.try_goto(&seo)?;
    owner.try_click("#seo-noindex option[value='0']")?;
    owner.try_click("form[action*='name=SaveSparkSettings'] button[type=submit]")?;
    wait_for(owner, "return document.querySelector('#seo-noindex option[value=\"0\"]')?.hasAttribute('selected')", &[])?;
    check_sitemap(reader, base, &public, true)?;
    Ok(())
}

fn check_sitemap(
    reader: &mut BrowserPage,
    base: &str,
    public: &str,
    included: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    reader.try_goto(&format!("{base}/sitemap.xml"))?;
    assert_eq!(
        reader.evaluate("return document.contentType", &[])?,
        "application/xml"
    );
    assert_eq!(reader.evaluate("return document.getElementsByTagNameNS('http://www.sitemaps.org/schemas/sitemap/0.9', 'urlset').length", &[])?, 1);
    assert_eq!(reader.evaluate("return [...document.getElementsByTagNameNS('http://www.sitemaps.org/schemas/sitemap/0.9', 'loc')].some(node => node.textContent === arguments[0])", &[public.into()])?, included);
    Ok(())
}
