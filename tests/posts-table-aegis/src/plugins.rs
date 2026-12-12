use aegis::BrowserPage;
use std::path::Path;
use std::time::{Duration, Instant};

fn wait_for(page: &BrowserPage, expression: &str) -> Result<(), Box<dyn std::error::Error>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if page.evaluate(expression, &[])? == true {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(format!("plugin UI did not reach its expected state: {expression}").into())
}

pub(super) fn check_plugins(
    page: &mut BrowserPage,
    base: &str,
    javascript: bool,
    screenshots: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let listing = format!("{base}/admin/plugins");
    page.set_viewport(1280, 900)?;
    page.try_goto(&listing)?;
    page.expect_text("Bricktory");
    wait_for(page, "const image=document.querySelector('[data-plugin-id] img'); return !!image && image.complete && image.naturalWidth > 0;")?;
    page.try_click("a[data-plugin-dialog='plugin-details-bricktory']")?;
    if javascript {
        wait_for(
            page,
            "return document.querySelector('#plugin-details-bricktory').matches(':modal');",
        )?;
        assert_eq!(page.current_url()?, listing);
        assert_eq!(
            page.evaluate("return !!document.activeElement.closest('dialog');", &[])?,
            true
        );
        std::fs::write(
            screenshots.join("plugin-details.png"),
            page.full_page_png()?,
        )?;
        page.try_click("dialog[open] button[aria-label='Close plugin details']")?;
        wait_for(page, "return !document.querySelector('dialog').open && document.activeElement.matches('a[data-plugin-dialog]');")?;
        page.set_viewport(390, 844)?;
        page.try_click("a[data-plugin-dialog='plugin-details-bricktory']")?;
        assert_eq!(page.evaluate("const box=document.querySelector('dialog').getBoundingClientRect(); return box.left>=0 && box.right<=innerWidth && document.documentElement.scrollWidth<=innerWidth;", &[])?, true);
        std::fs::write(
            screenshots.join("plugin-details-mobile.png"),
            page.full_page_png()?,
        )?;
        page.try_click("dialog[open] button[aria-label='Close plugin details']")?;
    } else {
        assert_eq!(
            page.current_url()?,
            format!("{base}/admin/plugins/bricktory")
        );
        page.expect_text("When you deactivate it");
        page.set_viewport(390, 844)?;
        assert_eq!(
            page.evaluate(
                "return document.documentElement.scrollWidth<=innerWidth;",
                &[]
            )?,
            true
        );
        std::fs::write(
            screenshots.join("plugin-details-native.png"),
            page.full_page_png()?,
        )?;
        page.try_click("a[href='/admin/plugins']")?;
        assert_eq!(page.current_url()?, listing);
    }
    Ok(())
}
