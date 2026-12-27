//! Spark SEO domain foundation. Not yet registered as an activatable plugin.
use crate::public_metadata::{content_canonical, description, Collection};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Empty overrides inherit the content title and plain-text excerpt.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct SeoOptions {
    pub title: String,
    pub description: String,
    pub noindex: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct InvalidOptions(pub BTreeMap<&'static str, &'static str>);

impl std::fmt::Display for InvalidOptions {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Invalid SEO options")
    }
}

impl std::error::Error for InvalidOptions {}

impl SeoOptions {
    /// Limits are storage policy, not a promise of search-result display length.
    pub fn validate(mut self) -> Result<Self, InvalidOptions> {
        self.title = normalize(&self.title);
        self.description = normalize(&self.description);
        let mut errors = BTreeMap::new();
        if self.title.chars().count() > 160 || self.title.chars().any(char::is_control) {
            errors.insert("title", "Enter an SEO title of at most 160 characters.");
        }
        if self.description.chars().count() > 320 || self.description.chars().any(char::is_control)
        {
            errors.insert(
                "description",
                "Enter an SEO description of at most 320 characters.",
            );
        }
        if errors.is_empty() {
            Ok(self)
        } else {
            Err(InvalidOptions(errors))
        }
    }
}

fn normalize(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Text values, never trusted HTML. The eventual head renderer must escape them.
#[derive(Debug, Serialize)]
pub struct SeoMetadata {
    pub title: String,
    pub description: Option<String>,
    pub robots: &'static str,
}

/// This is presentation only; callers must obtain content through public guards.
pub fn resolve(
    title: &str,
    site_title: &str,
    excerpt: &str,
    options: SeoOptions,
) -> Result<SeoMetadata, InvalidOptions> {
    let options = options.validate()?;
    let title = if options.title.is_empty() {
        let title = normalize(title);
        let site_title = normalize(site_title);
        if site_title.is_empty() || title == site_title {
            title
        } else if title.is_empty() {
            site_title
        } else {
            format!("{title} | {site_title}")
        }
    } else {
        options.title
    };
    Ok(SeoMetadata {
        title,
        description: if options.description.is_empty() {
            description(excerpt)
        } else {
            Some(options.description)
        },
        robots: if options.noindex {
            "noindex, follow"
        } else {
            "index, follow"
        },
    })
}

/// Read current publication state in one statement, never an editor draft list.
/// No HTTP endpoint is registered here. The host owns activation and transport.
pub fn sitemap(db: &Connection, site_address: &str) -> anyhow::Result<String> {
    let mut statement = db.prepare(SITEMAP_QUERY)?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    sitemap_from_rows(site_address, rows.map(|row| row.map_err(Into::into)))
}

pub(crate) const SITEMAP_QUERY: &str =
    "SELECT 'posts' AS collection, slug FROM legura_posts p WHERE status='published' AND trashed=0
     AND NOT EXISTS (SELECT 1 FROM legura_post_seo s WHERE s.content_id=p.id AND s.noindex=1 AND EXISTS(SELECT 1 FROM legura_plugins WHERE id='spark' AND enabled=1))
     UNION ALL
     SELECT 'pages', slug FROM legura_pages p WHERE status='published' AND trashed=0
     AND NOT EXISTS (SELECT 1 FROM legura_page_seo s WHERE s.content_id=p.id AND s.noindex=1 AND EXISTS(SELECT 1 FROM legura_plugins WHERE id='spark' AND enabled=1))
     ORDER BY collection, slug LIMIT 50000";

pub(crate) fn sitemap_from_rows(
    site_address: &str,
    rows: impl IntoIterator<Item = anyhow::Result<(String, String)>>,
) -> anyhow::Result<String> {
    const MAX_CONTENT_URLS: usize = 49_999;
    const MAX_XML_BYTES: usize = 8 * 1024 * 1024;
    anyhow::ensure!(
        !site_address.is_empty() && crate::general_settings::valid_address(site_address),
        "Configure an absolute public site address before generating a sitemap"
    );
    let mut root = url::Url::parse(site_address)?;
    if !root.path().ends_with('/') {
        root.set_path(&format!("{}/", root.path()));
    }
    anyhow::ensure!(
        root.as_str().len() < 2048,
        "Sitemap root URL exceeds the supported length"
    );
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");
    append_url(&mut xml, root.as_str());
    for (index, row) in rows.into_iter().enumerate() {
        anyhow::ensure!(
            index < MAX_CONTENT_URLS,
            "Sitemap index support is required for this site"
        );
        let (collection, slug) = row?;
        let collection = match collection.as_str() {
            "posts" => Collection::Posts,
            "pages" => Collection::Pages,
            _ => anyhow::bail!("Unknown sitemap collection"),
        };
        let canonical = content_canonical(site_address, &collection, &slug)
            .ok_or_else(|| anyhow::anyhow!("Invalid published sitemap path"))?;
        anyhow::ensure!(
            canonical.len() < 2048,
            "Sitemap content URL exceeds the supported length"
        );
        append_url(&mut xml, &canonical);
        anyhow::ensure!(
            xml.len() + "</urlset>\n".len() <= MAX_XML_BYTES,
            "Sitemap exceeds the native XML response limit"
        );
    }
    xml.push_str("</urlset>\n");
    anyhow::ensure!(
        xml.len() <= MAX_XML_BYTES,
        "Sitemap exceeds the uncompressed size limit"
    );
    Ok(xml)
}

fn append_url(xml: &mut String, address: &str) {
    xml.push_str("  <url><loc>");
    for character in address.chars() {
        match character {
            '&' => xml.push_str("&amp;"),
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            '\"' => xml.push_str("&quot;"),
            '\'' => xml.push_str("&apos;"),
            other => xml.push(other),
        }
    }
    xml.push_str("</loc></url>\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_overrides_inherit_without_duplicating_the_site_name() {
        let metadata = resolve(
            " Story\n title ",
            " My site ",
            " Some\n body ",
            SeoOptions::default(),
        )
        .unwrap();
        assert_eq!(metadata.title, "Story title | My site");
        assert_eq!(metadata.description.as_deref(), Some("Some body"));
        assert_eq!(metadata.robots, "index, follow");
        for (title, site, expected) in [
            ("Site", "Site", "Site"),
            ("", "Site", "Site"),
            ("Story", "", "Story"),
        ] {
            assert_eq!(
                resolve(title, site, "", SeoOptions::default())
                    .unwrap()
                    .title,
                expected
            );
        }
    }

    #[test]
    fn explicit_values_are_normalized_not_silently_truncated() {
        let metadata = resolve(
            "Story",
            "Site",
            "Body",
            SeoOptions {
                title: " Custom\n title ".into(),
                description: " Custom\t description ".into(),
                noindex: true,
            },
        )
        .unwrap();
        assert_eq!(metadata.title, "Custom title");
        assert_eq!(metadata.description.as_deref(), Some("Custom description"));
        assert_eq!(metadata.robots, "noindex, follow");
        let options = SeoOptions {
            title: "x".repeat(161),
            description: "x".repeat(321),
            noindex: false,
        };
        let errors = options.validate().unwrap_err();
        assert_eq!(errors.0.len(), 2);
        assert!(errors.0.contains_key("title"));
        assert!(errors.0.contains_key("description"));
    }

    #[test]
    fn unicode_limits_and_blank_description_are_consistent() {
        let options = SeoOptions {
            title: "\u{017e}".repeat(160),
            description: "\u{017e}".repeat(320),
            noindex: false,
        };
        assert!(options.validate().is_ok());
        assert_eq!(
            resolve("Title", "Site", " \n ", SeoOptions::default())
                .unwrap()
                .description,
            None
        );
        let metadata = resolve(
            "Title",
            "Site",
            &"\u{017e}".repeat(200),
            SeoOptions::default(),
        )
        .unwrap();
        assert_eq!(metadata.description.unwrap().chars().count(), 160);
    }

    #[test]
    fn control_characters_do_not_enter_saved_overrides() {
        for value in ["title\0", "description\u{7}"] {
            assert!(SeoOptions {
                title: value.into(),
                description: value.into(),
                noindex: false
            }
            .validate()
            .is_err());
        }
    }

    #[test]
    fn metadata_remains_text_and_unknown_options_are_rejected() {
        assert!(!serde_json::from_str::<SeoOptions>("{}").unwrap().noindex);
        let metadata = resolve(
            "<script> & \"title\"",
            "",
            "<literal>",
            SeoOptions::default(),
        )
        .unwrap();
        assert_eq!(metadata.title, "<script> & \"title\"");
        assert!(serde_json::from_str::<SeoOptions>(
            r#"{"title":"","description":"","noindex":false,"canonical":"javascript:bad"}"#
        )
        .is_err());
    }

    fn fixture() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        for (_, up, _) in crate::database_contract::MIGRATIONS {
            db.execute_batch(up).unwrap();
        }
        db.execute_batch(
            "INSERT INTO legura_posts(id,title,slug,body,status) VALUES
            ('visible','Visible','visible','Public','published'),
            ('secret','Secret','secret','Private','draft');
            INSERT INTO legura_pages(id,title,slug,body,status,trashed) VALUES
            ('about','About','about','Public','published',0),
            ('draft','Draft','private-page','Private','draft',0),
            ('trash','Trash','trashed-page','Private','draft',1);",
        )
        .unwrap();
        db
    }

    #[test]
    fn sitemap_reads_current_publication_and_never_emits_drafts_or_trash() {
        let db = fixture();
        let initial = sitemap(&db, "https://example.test/journal/").unwrap();
        assert!(initial.contains("https://example.test/journal/posts/visible"));
        assert!(initial.contains("https://example.test/journal/pages/about"));
        assert_eq!(initial.matches("<url>").count(), 3);
        for secret in ["secret", "private-page", "trashed-page", "Private"] {
            assert!(!initial.contains(secret));
        }
        db.execute(
            "UPDATE legura_posts SET status='published' WHERE id='secret'",
            [],
        )
        .unwrap();
        assert!(sitemap(&db, "https://example.test/journal")
            .unwrap()
            .contains("/posts/secret"));
        db.execute(
            "UPDATE legura_posts SET status='draft' WHERE id='secret'",
            [],
        )
        .unwrap();
        assert!(!sitemap(&db, "https://example.test/journal")
            .unwrap()
            .contains("/posts/secret"));
        assert_eq!(
            initial,
            sitemap(&db, "https://example.test/journal/").unwrap()
        );
    }

    #[test]
    fn sitemap_requires_a_configured_safe_origin_and_available_schema() {
        let db = fixture();
        for origin in [
            "",
            "//example.test",
            "javascript:alert(1)",
            "https://user:pass@example.test",
            "https://example.test/?q=1",
            "https://example.test/#private",
            "https://example.test/\\evil",
        ] {
            assert!(sitemap(&db, origin).is_err(), "{origin}");
        }
        assert!(sitemap(
            &Connection::open_in_memory().unwrap(),
            "https://example.test"
        )
        .is_err());
        db.execute(
            "UPDATE legura_pages SET slug='../private' WHERE id='about'",
            [],
        )
        .unwrap();
        assert!(sitemap(&db, "https://example.test").is_err());
    }

    #[test]
    fn sitemap_refuses_to_silently_truncate_a_large_site() {
        let db = fixture();
        db.execute_batch(
            "DELETE FROM legura_posts; DELETE FROM legura_pages;
            WITH RECURSIVE numbers(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM numbers WHERE n<49999)
            INSERT INTO legura_posts(id,title,slug,body,status)
            SELECT 'p-'||n, 'Post', 'post-'||n, 'Body', 'published' FROM numbers;",
        )
        .unwrap();
        assert_eq!(
            sitemap(&db, "https://example.test")
                .unwrap()
                .matches("<url>")
                .count(),
            50000
        );
        db.execute("INSERT INTO legura_posts(id,title,slug,body,status) VALUES ('extra','Extra','extra','Body','published')", []).unwrap();
        assert!(sitemap(&db, "https://example.test").is_err());
    }

    #[test]
    fn xml_escaping_is_separate_from_url_construction() {
        let db = fixture();
        let xml = sitemap(&db, "https://example.test/a&b").unwrap();
        assert!(xml.contains("https://example.test/a&amp;b/posts/visible"));
        assert!(!xml.contains("a&b"));
        let mut text = String::new();
        append_url(&mut text, "<&>\"'");
        assert_eq!(text, "  <url><loc>&lt;&amp;&gt;&quot;&apos;</loc></url>\n");
    }

    #[test]
    fn sitemap_rejects_oversize_xml_and_overlong_urls_without_partial_output() {
        let db = fixture();
        assert!(sitemap(&db, &format!("https://example.test/{}", "x".repeat(2020))).is_err());
        db.execute_batch(
            "DELETE FROM legura_posts; DELETE FROM legura_pages;
            WITH RECURSIVE numbers(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM numbers WHERE n<9000)
            INSERT INTO legura_posts(id,title,slug,body,status)
            SELECT 'p-'||n,'Post','post-'||n,'Body','published' FROM numbers;",
        )
        .unwrap();
        let error = sitemap(&db, &format!("https://example.test/{}", "x".repeat(950))).unwrap_err();
        assert!(error.to_string().contains("native XML response limit"));
    }
}
