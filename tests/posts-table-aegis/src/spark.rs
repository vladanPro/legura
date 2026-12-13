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
    while page.evaluate(script, &args)? != true {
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
    let state = if enabled { "true" } else { "false" };
    if owner.evaluate(
        "return document.querySelector('[data-plugin-id=spark]').dataset.active",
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
) -> Result<(), Box<dyn std::error::Error>> {
    let mut reader = BrowserPage::connect(context.endpoint, context.options.clone())?;
    let result = exercise(owner, &mut reader, mode, screenshots, context.base_url);
    let closed = reader.close();
    result?;
    closed?;
    Ok(())
}

fn exercise(
    owner: &BrowserPage,
    reader: &mut BrowserPage,
    mode: &str,
    screenshots: &Path,
    base: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    owner.set_viewport(1280, 900)?;
    owner.try_goto(&format!("{base}/admin/settings"))?;
    owner.clear_text("#site_address")?;
    owner.type_text("#site_address", base)?;
    owner.try_click("form[action*='name=SaveSiteContact'] button[type=submit]")?;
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
    check_sitemap(reader, base, &public, false)?;

    owner.try_goto(&seo)?;
    owner.try_click("#seo-noindex option[value='0']")?;
    owner.try_click("form[action*='name=SaveSparkSettings'] button[type=submit]")?;
    wait_for(owner, "return document.querySelector('#seo-noindex option[value=\"0\"]')?.hasAttribute('selected')", &[])?;
    check_sitemap(reader, base, &public, true)?;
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
    println!("Aegis: Spark native validation/retry, saved settings, anonymous sharing, noindex sitemap and disable/re-enable passed ({mode})");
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
