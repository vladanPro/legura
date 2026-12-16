//! One migration/compatibility contract for maintenance and recovered data.
use anyhow::{ensure, Result};
use axonyx_runtime::backend::AxMigration;
use rusqlite::Connection;
use sha2::{Digest, Sha256};

pub const MIGRATIONS: &[(&str, &str, &str)] = &[
    (
        "20261008000000_001",
        include_str!("../db/migrations/20261008000000_001_identity/up.sql"),
        include_str!("../db/migrations/20261008000000_001_identity/down.sql"),
    ),
    (
        "20261009000000_002",
        include_str!("../db/migrations/20261009000000_002_posts/up.sql"),
        include_str!("../db/migrations/20261009000000_002_posts/down.sql"),
    ),
    (
        "20261012000000_003",
        include_str!("../db/migrations/20261012000000_003_richtext/up.sql"),
        include_str!("../db/migrations/20261012000000_003_richtext/down.sql"),
    ),
    (
        "20261018000000_004",
        include_str!("../db/migrations/20261018000000_004_media/up.sql"),
        include_str!("../db/migrations/20261018000000_004_media/down.sql"),
    ),
    (
        "20261019000000_005",
        include_str!("../db/migrations/20261019000000_005_post_images/up.sql"),
        include_str!("../db/migrations/20261019000000_005_post_images/down.sql"),
    ),
    (
        "20261023000000_006",
        include_str!("../db/migrations/20261023000000_006_media_cleanup/up.sql"),
        include_str!("../db/migrations/20261023000000_006_media_cleanup/down.sql"),
    ),
    (
        "20261104000000_007",
        include_str!("../db/migrations/20261104000000_007_public_theme/up.sql"),
        include_str!("../db/migrations/20261104000000_007_public_theme/down.sql"),
    ),
    (
        "20261109000000_008",
        include_str!("../db/migrations/20261109000000_008_pages/up.sql"),
        include_str!("../db/migrations/20261109000000_008_pages/down.sql"),
    ),
    (
        "20261110000000_009",
        include_str!("../db/migrations/20261110000000_009_languages/up.sql"),
        include_str!("../db/migrations/20261110000000_009_languages/down.sql"),
    ),
    (
        "20261111000000_010",
        include_str!("../db/migrations/20261111000000_010_navigation/up.sql"),
        include_str!("../db/migrations/20261111000000_010_navigation/down.sql"),
    ),
    (
        "20261111010000_011",
        include_str!("../db/migrations/20261111010000_011_public_interface_language/up.sql"),
        include_str!("../db/migrations/20261111010000_011_public_interface_language/down.sql"),
    ),
    (
        "20261112000000_012",
        include_str!("../db/migrations/20261112000000_012_public_color_mode/up.sql"),
        include_str!("../db/migrations/20261112000000_012_public_color_mode/down.sql"),
    ),
    (
        "20261112010000_013",
        include_str!("../db/migrations/20261112010000_013_public_palette/up.sql"),
        include_str!("../db/migrations/20261112010000_013_public_palette/down.sql"),
    ),
    (
        "20261114000000_014",
        include_str!("../db/migrations/20261114000000_014_post_trash/up.sql"),
        include_str!("../db/migrations/20261114000000_014_post_trash/down.sql"),
    ),
    (
        "20261114010000_015",
        include_str!("../db/migrations/20261114010000_015_page_trash/up.sql"),
        include_str!("../db/migrations/20261114010000_015_page_trash/down.sql"),
    ),
    (
        "20261114020000_016",
        include_str!("../db/migrations/20261114020000_016_post_creation_metadata/up.sql"),
        include_str!("../db/migrations/20261114020000_016_post_creation_metadata/down.sql"),
    ),
    (
        "20261114030000_017",
        include_str!("../db/migrations/20261114030000_017_general_settings/up.sql"),
        include_str!("../db/migrations/20261114030000_017_general_settings/down.sql"),
    ),
    (
        "20261115000000_018",
        include_str!("../db/migrations/20261115000000_018_account_roles/up.sql"),
        include_str!("../db/migrations/20261115000000_018_account_roles/down.sql"),
    ),
    (
        "20261118000000_019",
        include_str!("../db/migrations/20261118000000_019_account_status/up.sql"),
        include_str!("../db/migrations/20261118000000_019_account_status/down.sql"),
    ),
    (
        "20261119000000_020",
        include_str!("../db/migrations/20261119000000_020_post_categories/up.sql"),
        include_str!("../db/migrations/20261119000000_020_post_categories/down.sql"),
    ),
    (
        "20261122000000_021",
        include_str!("../db/migrations/20261122000000_021_public_theme_bundles/up.sql"),
        include_str!("../db/migrations/20261122000000_021_public_theme_bundles/down.sql"),
    ),
    (
        "20261203000000_022",
        include_str!("../db/migrations/20261203000000_022_site_starter/up.sql"),
        include_str!("../db/migrations/20261203000000_022_site_starter/down.sql"),
    ),
    (
        "20261205000000_023",
        include_str!("../db/migrations/20261205000000_023_homepage/up.sql"),
        include_str!("../db/migrations/20261205000000_023_homepage/down.sql"),
    ),
    (
        "20261205010000_024",
        include_str!("../db/migrations/20261205010000_024_site_icon_media/up.sql"),
        include_str!("../db/migrations/20261205010000_024_site_icon_media/down.sql"),
    ),
    (
        "20261206000000_025",
        include_str!("../db/migrations/20261206000000_025_bricktory_drafts/up.sql"),
        include_str!("../db/migrations/20261206000000_025_bricktory_drafts/down.sql"),
    ),
    (
        "20261206010000_026",
        include_str!("../db/migrations/20261206010000_026_bricktory_publications/up.sql"),
        include_str!("../db/migrations/20261206010000_026_bricktory_publications/down.sql"),
    ),
    (
        "20261206020000_027",
        include_str!("../db/migrations/20261206020000_027_blank_home_menu/up.sql"),
        include_str!("../db/migrations/20261206020000_027_blank_home_menu/down.sql"),
    ),
    (
        "20261212000000_028",
        include_str!("../db/migrations/20261212000000_028_plugins/up.sql"),
        include_str!("../db/migrations/20261212000000_028_plugins/down.sql"),
    ),
    (
        "20261213000000_029",
        include_str!("../db/migrations/20261213000000_029_spark_seo/up.sql"),
        include_str!("../db/migrations/20261213000000_029_spark_seo/down.sql"),
    ),
    (
        "20261214000000_030",
        include_str!("../db/migrations/20261214000000_030_spark_home_seo/up.sql"),
        include_str!("../db/migrations/20261214000000_030_spark_home_seo/down.sql"),
    ),
    (
        "20261215000000_031",
        include_str!("../db/migrations/20261215000000_031_dinamik_theme/up.sql"),
        include_str!("../db/migrations/20261215000000_031_dinamik_theme/down.sql"),
    ),
    (
        "20261216000000_032",
        include_str!("../db/migrations/20261216000000_032_page_layout/up.sql"),
        include_str!("../db/migrations/20261216000000_032_page_layout/down.sql"),
    ),
];

pub fn migration_hash(up: &str, down: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(b"axonyx-migration-v1\0");
    hash.update(up.replace("\r\n", "\n"));
    hash.update(b"\0");
    hash.update(down.replace("\r\n", "\n"));
    format!("{:x}", hash.finalize())
}

pub fn embedded_migrations() -> Vec<AxMigration> {
    MIGRATIONS
        .iter()
        .map(|(version, up, down)| AxMigration {
            version: (*version).into(),
            name: match *version {
                "20261008000000_001" => "identity",
                "20261009000000_002" => "posts",
                "20261012000000_003" => "richtext",
                "20261018000000_004" => "media",
                "20261019000000_005" => "post_images",
                "20261023000000_006" => "media_cleanup",
                "20261104000000_007" => "public_theme",
                "20261109000000_008" => "pages",
                "20261110000000_009" => "languages",
                "20261111000000_010" => "navigation",
                "20261111010000_011" => "public_interface_language",
                "20261112000000_012" => "public_color_mode",
                "20261112010000_013" => "public_palette",
                "20261114000000_014" => "post_trash",
                "20261114010000_015" => "page_trash",
                "20261114020000_016" => "post_creation_metadata",
                "20261114030000_017" => "general_settings",
                "20261115000000_018" => "account_roles",
                "20261118000000_019" => "account_status",
                "20261119000000_020" => "post_categories",
                "20261122000000_021" => "public_theme_bundles",
                "20261203000000_022" => "site_starter",
                "20261205000000_023" => "homepage",
                "20261205010000_024" => "site_icon_media",
                "20261206000000_025" => "bricktory_drafts",
                "20261206010000_026" => "bricktory_publications",
                "20261206020000_027" => "blank_home_menu",
                "20261212000000_028" => "plugins",
                "20261213000000_029" => "spark_seo",
                "20261214000000_030" => "spark_home_seo",
                "20261215000000_031" => "dinamik_theme",
                "20261216000000_032" => "page_layout",
                _ => unreachable!("embedded migration name is missing"),
            }
            .into(),
            checksum: migration_hash(up, down),
            up_sql: (*up).into(),
            down_sql: (*down).into(),
        })
        .collect()
}

pub fn validate_structure(connection: &Connection) -> Result<usize> {
    let integrity: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    ensure!(integrity == "ok", "SQLite integrity check failed");
    ensure!(
        !connection.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "foreign-key integrity check failed"
    );
    for sql in [
        "SELECT id, email, role FROM legura_users LIMIT 0",
        "SELECT user_id, email, password_hash FROM legura_credentials LIMIT 0",
        "SELECT id, site_name, admin_id FROM legura_installation LIMIT 0",
        "SELECT id, title, slug, body, status FROM legura_posts LIMIT 0",
    ] {
        connection.prepare(sql)?;
    }
    let count: usize =
        connection.query_row("SELECT count(*) FROM _axonyx_migrations", [], |row| {
            row.get(0)
        })?;
    ensure!(
        (2..=MIGRATIONS.len()).contains(&count),
        "unsupported migration history"
    );
    for (version, up, down) in MIGRATIONS.iter().take(count) {
        let checksum: String = connection.query_row(
            "SELECT checksum FROM _axonyx_migrations WHERE version = ?1",
            [version],
            |row| row.get(0),
        )?;
        ensure!(
            checksum == migration_hash(up, down),
            "migration checksum does not match this maintenance build"
        );
    }
    if count >= 7 {
        let (id, theme): (i64, String) = connection.query_row(
            "SELECT id, theme FROM legura_public_theme WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        ensure!(
            id == 1
                && (matches!(theme.as_str(), "default" | "editorial")
                    || (count >= 21 && theme == "legura")
                    || (count >= 31 && theme == "dinamik")),
            "invalid public theme"
        );
    }
    if count >= 12 {
        let valid: bool = connection.query_row(
            "SELECT color_mode IN ('light', 'dark') FROM legura_public_theme WHERE id = 1",
            [],
            |row| row.get(0),
        )?;
        ensure!(valid, "invalid public color mode");
    }
    if count >= 13 {
        let valid: bool = connection.query_row(
            "SELECT palette IN ('theme', 'silver', 'bronze', 'gold') FROM legura_public_theme WHERE id = 1",
            [],
            |row| row.get(0),
        )?;
        ensure!(valid, "invalid public palette");
    }
    if count >= 14 {
        ensure!(
            !connection.prepare("SELECT 1 FROM legura_posts WHERE trashed NOT IN (0, 1) OR (trashed = 1 AND status != 'draft')")?.exists([])?,
            "invalid post trash state"
        );
    }
    if count >= 15 {
        ensure!(
            !connection.prepare("SELECT 1 FROM legura_pages WHERE trashed NOT IN (0, 1) OR (trashed = 1 AND status != 'draft')")?.exists([])?,
            "invalid page trash state"
        );
    }
    if count >= 17 {
        ensure!(
            connection
                .prepare("SELECT 1 FROM legura_general_settings WHERE id = 1")?
                .exists([])?,
            "missing general settings"
        );
    }
    if count >= 18 {
        ensure!(
            !connection
                .prepare("SELECT 1 FROM legura_installation i LEFT JOIN legura_users u ON u.id = i.admin_id WHERE u.role IS NOT 'admin'")?
                .exists([])?,
            "installation owner is not an administrator"
        );
    }
    if count >= 19 {
        ensure!(
            !connection
                .prepare("SELECT 1 FROM legura_users WHERE role = 'admin' AND status != 'active'")?
                .exists([])?,
            "administrator account is inactive"
        );
    }
    if count >= 20 {
        connection.prepare("SELECT id, name, slug FROM legura_categories LIMIT 0")?;
        connection.prepare("SELECT post_id, category_id FROM legura_post_categories LIMIT 0")?;
    }
    if count >= 9 {
        let valid: bool = connection.query_row(
            "SELECT admin_language IN ('en', 'sr-Latn') AND site_language IN ('en', 'sr-Latn') FROM legura_languages WHERE id = 1",
            [],
            |row| row.get(0),
        )?;
        ensure!(valid, "invalid language preferences");
    }
    if count >= 10 {
        let locations: usize = connection.query_row(
            "SELECT COUNT(*) FROM legura_menu_locations WHERE location IN ('header', 'footer')",
            [],
            |row| row.get(0),
        )?;
        ensure!(locations == 2, "invalid navigation locations");
        connection.prepare("SELECT id, name FROM legura_menus LIMIT 0")?;
        connection
            .prepare("SELECT menu_id, page_id, position, visible FROM legura_menu_items LIMIT 0")?;
    }
    if count >= 11 {
        let valid: bool = connection.query_row(
            "SELECT interface_language IN ('en', 'fr') AND interface_switcher IN (0, 1) FROM legura_languages WHERE id = 1",
            [],
            |row| row.get(0),
        )?;
        ensure!(valid, "invalid public interface language preferences");
    }
    if count >= 22 {
        connection.prepare("SELECT starter FROM legura_installation LIMIT 0")?;
        connection
            .prepare("SELECT menu_id, target, position, visible FROM legura_menu_routes LIMIT 0")?;
        connection.prepare("SELECT menu_id, entry_id, kind, title, status, href, position, visible FROM legura_navigation_entries LIMIT 0")?;
    }
    if count >= 23 {
        connection.prepare("SELECT homepage_page_id FROM legura_public_theme LIMIT 0")?;
    }
    if count >= 24 {
        connection.prepare("SELECT site_icon_media_id FROM legura_general_settings LIMIT 0")?;
    }
    if count >= 25 {
        connection.prepare("SELECT page_id, document FROM legura_bricktory_drafts LIMIT 0")?;
    }
    if count >= 26 {
        connection
            .prepare("SELECT page_id, document FROM legura_bricktory_publications LIMIT 0")?;
    }
    if count >= 28 {
        connection.prepare("SELECT id, enabled FROM legura_plugins LIMIT 0")?;
        ensure!(
            !connection
                .prepare(
                    if count >= 29 {
                        "SELECT 1 FROM legura_plugins WHERE id NOT IN ('bricktory','spark') OR enabled NOT IN (0,1)"
                    } else {
                        "SELECT 1 FROM legura_plugins WHERE id != 'bricktory' OR enabled NOT IN (0,1)"
                    }
                )?
                .exists([])?,
            "invalid built-in plugin settings"
        );
    }
    if count >= 29 {
        connection
            .prepare("SELECT content_id,title,description,noindex FROM legura_post_seo LIMIT 0")?;
        connection
            .prepare("SELECT content_id,title,description,noindex FROM legura_page_seo LIMIT 0")?;
    }
    if count >= 30 {
        connection.prepare("SELECT id,title,description FROM legura_home_seo LIMIT 0")?;
    }
    if count >= 32 {
        connection.prepare("SELECT layout_id FROM legura_pages LIMIT 0")?;
        ensure!(
            !connection
                .prepare("SELECT 1 FROM legura_pages WHERE layout_id NOT IN ('inherit', 'standard', 'wide')")?
                .exists([])?,
            "invalid page layout"
        );
    }
    Ok(count)
}

pub fn validate(connection: &Connection) -> Result<()> {
    let count = validate_structure(connection)?;
    if count >= 3 {
        ensure!(
            crate::content_audit::audit(connection)?.invalid == 0,
            "Stored post content is invalid; backup verification refused"
        );
    }
    if count >= 25 {
        let mut statement = connection.prepare("SELECT document FROM legura_bricktory_drafts")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        for document in rows {
            ensure!(
                crate::bricktory::canonical_document(&document?).is_some(),
                "Invalid Bricktory draft; backup verification refused"
            );
        }
    }
    if count >= 26 {
        let mut statement =
            connection.prepare("SELECT document FROM legura_bricktory_publications")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        for document in rows {
            ensure!(
                crate::bricktory::is_publishable_document(&document?),
                "Invalid published Bricktory layout; backup verification refused"
            );
        }
    }
    for (first_migration, sql) in [
        (29, "SELECT title,description,noindex FROM legura_post_seo"),
        (29, "SELECT title,description,noindex FROM legura_page_seo"),
        (30, "SELECT title,description,0 FROM legura_home_seo"),
    ] {
        if count >= first_migration {
            let mut statement = connection.prepare(sql)?;
            let rows = statement.query_map([], |row| {
                Ok(crate::spark_seo::SeoOptions {
                    title: row.get(0)?,
                    description: row.get(1)?,
                    noindex: row.get(2)?,
                })
            })?;
            for options in rows {
                ensure!(
                    options?.validate().is_ok(),
                    "Invalid Spark settings; backup verification refused"
                );
            }
        }
    }
    Ok(())
}

type SchemaRow = (String, String, String, Option<String>);
fn schema(connection: &Connection) -> rusqlite::Result<Vec<SchemaRow>> {
    let mut statement = connection.prepare(
        "SELECT type, name, tbl_name, sql FROM sqlite_schema
         WHERE name NOT GLOB 'sqlite_*' AND name <> '_axonyx_migrations'
           AND NOT (type = 'table' AND name = 'ax_sessions')
           AND NOT (type = 'index' AND name = 'ax_sessions_expires_at_idx' AND tbl_name = 'ax_sessions')
         ORDER BY type, name",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get::<_, Option<String>>(3)?
                .map(|sql| sql.replace("\r\n", "\n")),
        ))
    })?;
    rows.collect()
}

// The runtime can create these objects at startup; migration 019 also needs
// them before the server starts. Check their shape separately from product SQL.
fn validate_runtime_sessions(connection: &Connection) -> Result<()> {
    let objects: usize = connection.query_row(
        "SELECT COUNT(*) FROM sqlite_schema WHERE name IN ('ax_sessions', 'ax_sessions_expires_at_idx')",
        [], |row| row.get(0),
    )?;
    if objects == 0 {
        return Ok(());
    }
    ensure!(
        objects == 2,
        "Recovered runtime session schema is incomplete"
    );
    let kind: String = connection.query_row(
        "SELECT type FROM sqlite_schema WHERE name='ax_sessions'",
        [],
        |row| row.get(0),
    )?;
    ensure!(
        kind == "table",
        "Recovered runtime sessions must be a table"
    );
    let mut statement = connection.prepare("PRAGMA table_info(ax_sessions)")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, bool>(3)?,
            row.get::<_, Option<String>>(4)?,
            row.get::<_, u32>(5)?,
        ))
    })?;
    let columns = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    let expected = [
        ("id", "TEXT", 1),
        ("subject", "TEXT", 0),
        ("data_json", "TEXT", 0),
        ("created_at_unix", "INTEGER", 0),
        ("last_seen_at_unix", "INTEGER", 0),
        ("expires_at_unix", "INTEGER", 0),
    ]
    .map(|(name, kind, pk)| (name.to_owned(), kind.to_owned(), true, None, pk));
    ensure!(
        columns == expected,
        "Recovered runtime session columns are incompatible"
    );
    let mut statement = connection.prepare("PRAGMA index_info(ax_sessions_expires_at_idx)")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(2))?;
    ensure!(
        rows.collect::<rusqlite::Result<Vec<_>>>()? == ["expires_at_unix"],
        "Recovered runtime session expiry index is incompatible"
    );
    let index: (String, String) = connection.query_row(
        "SELECT type, tbl_name FROM sqlite_schema WHERE name='ax_sessions_expires_at_idx'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    ensure!(
        index == ("index".into(), "ax_sessions".into()),
        "Recovered runtime expiry index belongs to another table"
    );
    let mut statement = connection.prepare("PRAGMA index_list(ax_sessions)")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(1)?,
            row.get::<_, bool>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, bool>(4)?,
        ))
    })?;
    let mut indexes = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    indexes.sort();
    ensure!(
        indexes
            == vec![
                (
                    "ax_sessions_expires_at_idx".into(),
                    false,
                    "c".into(),
                    false
                ),
                (
                    "sqlite_autoindex_ax_sessions_1".into(),
                    true,
                    "pk".into(),
                    false
                ),
            ],
        "Recovered runtime session indexes are incompatible"
    );
    Ok(())
}

/// Strict source-pilot recovery gate. Only the exact current product schema is
/// accepted; alternate DDL, plugin tables and historical versions need a later
/// explicit compatibility policy. No user database migrations are executed.
pub fn validate_current(connection: &Connection) -> Result<()> {
    validate_recovery_schema(connection, true).map(|_| ())
}

pub(crate) fn validate_rehearsal_schema(connection: &Connection) -> Result<usize> {
    validate_recovery_schema(connection, false)
}

fn validate_recovery_schema(connection: &Connection, require_current: bool) -> Result<usize> {
    let ledger_type: String = connection.query_row(
        "SELECT type FROM sqlite_schema WHERE name = '_axonyx_migrations'",
        [],
        |row| row.get(0),
    )?;
    ensure!(
        ledger_type == "table",
        "Recovered migration history must be a table"
    );
    let count = validate_structure(connection)?;
    if require_current {
        ensure!(count == MIGRATIONS.len(),
            "Recovered database requires the current product migrations; no automatic upgrade was performed");
    } else {
        ensure!(
            count >= 6,
            "Upgrade rehearsal requires the media cleanup migration or newer"
        );
    }
    let expected = Connection::open_in_memory()?;
    for (_, up, _) in &MIGRATIONS[..count] {
        expected.execute_batch(up)?;
    }
    ensure!(
        schema(connection)? == schema(&expected)?,
        "Recovered product schema differs from this maintenance build"
    );
    validate_runtime_sessions(connection)?;
    for migration in embedded_migrations().into_iter().take(count) {
        let name: String = connection.query_row(
            "SELECT name FROM _axonyx_migrations WHERE version = ?",
            [&migration.version],
            |row| row.get(0),
        )?;
        ensure!(
            name == migration.name,
            "Recovered migration name differs from this maintenance build"
        );
    }
    ensure!(
        crate::content_audit::audit(connection)?.invalid == 0,
        "Recovered post content is incompatible"
    );
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_migration_does_not_seed_an_existing_site() -> Result<()> {
        let db = Connection::open_in_memory()?;
        let (starter, previous) = MIGRATIONS[..22].split_last().expect("starter migration");
        for (_, up, _) in previous {
            db.execute_batch(up)?;
        }
        db.execute_batch(
            "INSERT INTO legura_users (id, email, role) VALUES ('owner', 'owner@example.test', 'admin');
             INSERT INTO legura_installation (id, site_name, admin_id) VALUES (1, 'Existing site', 'owner');
             INSERT INTO legura_pages (id, title, slug, body, status) VALUES ('existing', 'Existing', 'about', 'Original text', 'published');
             INSERT INTO legura_menus (id, name) VALUES ('original', 'Main menu');
             UPDATE legura_menu_locations SET menu_id = 'original' WHERE location = 'header';",
        )?;
        db.execute_batch(starter.1)?;
        assert_eq!(
            db.query_row(
                "SELECT site_name, starter FROM legura_installation",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            )?,
            ("Existing site".into(), "blank".into())
        );
        assert_eq!(
            db.query_row(
                "SELECT body FROM legura_pages WHERE slug = 'about'",
                [],
                |row| row.get::<_, String>(0)
            )?,
            "Original text"
        );
        assert_eq!(
            db.query_row(
                "SELECT menu_id FROM legura_menu_locations WHERE location = 'header'",
                [],
                |row| row.get::<_, String>(0)
            )?,
            "original"
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM legura_menu_routes", [], |row| row
                .get::<_, usize>(
                0
            ))?,
            0
        );
        let post_count: usize =
            db.query_row("SELECT count(*) FROM legura_posts", [], |row| row.get(0))?;
        assert_eq!(post_count, 0);
        Ok(())
    }

    #[test]
    fn blank_home_menu_seeds_only_new_blank_installations() -> Result<()> {
        fn initialize(starter: &str, before_migration: bool) -> Result<Connection> {
            let db = Connection::open_in_memory()?;
            db.execute_batch("PRAGMA foreign_keys=ON;")?;
            let position = MIGRATIONS
                .iter()
                .position(|migration| migration.0 == "20261206020000_027")
                .expect("blank home menu migration");
            let menu = &MIGRATIONS[position];
            for (_, up, _) in &MIGRATIONS[..position] {
                db.execute_batch(up)?;
            }
            if !before_migration {
                db.execute_batch(menu.1)?;
            }
            db.execute_batch(
                "INSERT INTO legura_users (id, email, role) VALUES ('owner', 'owner@example.test', 'admin');",
            )?;
            db.execute(
                "INSERT INTO legura_installation (id, site_name, admin_id, starter) VALUES (1, 'Example', 'owner', ?1)",
                [starter],
            )?;
            if before_migration {
                db.execute_batch(menu.1)?;
            }
            Ok(db)
        }
        let links = |db: &Connection| -> Result<Vec<String>> {
            let mut statement = db.prepare(
                "SELECT entry.href FROM legura_navigation_entries entry
                 JOIN legura_menu_locations location ON location.menu_id = entry.menu_id
                 WHERE location.location = 'header' AND entry.visible = 1 ORDER BY entry.position",
            )?;
            let result = statement
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(result)
        };
        let blank = initialize("blank", false)?;
        assert_eq!(links(&blank)?, ["/"]);
        assert_eq!(
            blank.query_row("SELECT count(*) FROM legura_pages", [], |row| row
                .get::<_, usize>(0))?,
            0
        );
        assert_eq!(
            blank.query_row("SELECT count(*) FROM legura_posts", [], |row| row
                .get::<_, usize>(0))?,
            0
        );
        assert_eq!(
            links(&initialize("basic", false)?)?,
            ["/", "/pages/about", "/posts"]
        );
        assert!(links(&initialize("blank", true)?)?.is_empty());
        let (_, _, down) = MIGRATIONS
            .iter()
            .find(|migration| migration.0 == "20261206020000_027")
            .unwrap();
        blank.execute_batch(down)?;
        assert_eq!(links(&blank)?, ["/"]);
        Ok(())
    }

    #[test]
    fn site_icon_migration_preserves_path_and_clears_deleted_selection() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch("PRAGMA foreign_keys = ON;")?;
        for (_, up, _) in &MIGRATIONS[..23] {
            db.execute_batch(up)?;
        }
        let previous_schema = schema(&db)?;
        db.execute(
            "UPDATE legura_general_settings SET site_icon='/custom.png'",
            [],
        )?;
        let (_, up, down) = MIGRATIONS[23];
        db.execute_batch(up)?;
        let id = "a".repeat(64);
        db.execute(
            "INSERT INTO legura_media VALUES (?1, 'local-media', 'image/png', 1, 1, 1, ?1)",
            [&id],
        )?;
        db.execute(
            "UPDATE legura_general_settings SET site_icon_media_id=? WHERE id=1",
            [&id],
        )?;
        db.execute("DELETE FROM legura_media WHERE id=?", [&id])?;
        let (path, selection): (String, Option<String>) = db.query_row(
            "SELECT site_icon, site_icon_media_id FROM legura_general_settings WHERE id=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!((path.as_str(), selection), ("/custom.png", None));
        db.execute_batch(down)?;
        assert_eq!(schema(&db)?, previous_schema);
        Ok(())
    }

    #[test]
    fn homepage_migration_defaults_to_posts_and_clears_deleted_pages() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch("PRAGMA foreign_keys = ON;")?;
        for (_, up, _) in &MIGRATIONS[..22] {
            db.execute_batch(up)?;
        }
        let previous_schema = schema(&db)?;
        let (_, up, down) = MIGRATIONS[22];
        db.execute_batch(up)?;
        let homepage = || -> rusqlite::Result<Option<String>> {
            db.query_row(
                "SELECT homepage_page_id FROM legura_public_theme WHERE id = 1",
                [],
                |row| row.get(0),
            )
        };
        assert_eq!(homepage()?, None);
        db.execute_batch(
            "INSERT INTO legura_pages (id, title, slug, body, status)
             VALUES ('home', 'Home', 'home', 'Welcome', 'published');
             UPDATE legura_public_theme SET homepage_page_id = 'home' WHERE id = 1;",
        )?;
        assert_eq!(homepage()?.as_deref(), Some("home"));
        db.execute_batch("DELETE FROM legura_pages WHERE id = 'home';")?;
        assert_eq!(homepage()?, None);
        db.execute_batch(down)?;
        assert_eq!(schema(&db)?, previous_schema);
        Ok(())
    }

    #[test]
    fn theme_bundle_migration_preserves_settings_and_historical_schema() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        for (_, up, _) in &MIGRATIONS[..20] {
            db.execute_batch(up)?;
        }
        let previous_schema = schema(&db)?;
        db.execute_batch(
            "UPDATE legura_public_theme SET theme='editorial', color_mode='dark', palette='gold'",
        )?;
        let (_, up, down) = MIGRATIONS[20];
        db.execute_batch(up)?;
        let appearance = |db: &Connection| -> rusqlite::Result<[String; 3]> {
            db.query_row(
                "SELECT theme, color_mode, palette FROM legura_public_theme",
                [],
                |row| Ok([row.get::<_, String>(0)?, row.get(1)?, row.get(2)?]),
            )
        };
        assert_eq!(appearance(&db)?, ["editorial", "dark", "gold"]);
        db.execute_batch("UPDATE legura_public_theme SET theme='legura'")?;
        {
            let tx = db.transaction()?;
            assert!(tx.execute_batch(down).is_err());
            tx.rollback()?;
        }
        assert_eq!(appearance(&db)?, ["legura", "dark", "gold"]);
        db.execute_batch("UPDATE legura_public_theme SET theme='editorial'")?;
        let tx = db.transaction()?;
        tx.execute_batch(down)?;
        tx.commit()?;
        assert!(schema(&db)? == previous_schema);
        assert_eq!(appearance(&db)?, ["editorial", "dark", "gold"]);
        Ok(())
    }

    #[test]
    fn dinamik_migration_preserves_homepage_and_rejects_active_downgrade() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        for (_, up, _) in &MIGRATIONS[..30] {
            db.execute_batch(up)?;
        }
        let previous_schema = schema(&db)?;
        db.execute_batch(
            "INSERT INTO legura_pages(id, title, slug, body, status, trashed)
             VALUES ('home', 'Home', 'home', 'Content', 'published', 0);
             UPDATE legura_public_theme SET theme='legura', color_mode='dark',
                 palette='gold', homepage_page_id='home'",
        )?;
        let (_, up, down) = MIGRATIONS[30];
        db.execute_batch(up)?;
        let settings = |db: &Connection| -> rusqlite::Result<[String; 4]> {
            db.query_row(
                "SELECT theme, color_mode, palette, homepage_page_id FROM legura_public_theme",
                [],
                |row| Ok([row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?]),
            )
        };
        assert_eq!(settings(&db)?, ["legura", "dark", "gold", "home"]);
        db.execute_batch("UPDATE legura_public_theme SET theme='dinamik'")?;
        let tx = db.transaction()?;
        assert!(tx.execute_batch(down).is_err());
        tx.rollback()?;
        assert_eq!(settings(&db)?, ["dinamik", "dark", "gold", "home"]);
        db.execute_batch("UPDATE legura_public_theme SET theme='legura'")?;
        db.execute_batch(down)?;
        assert_eq!(settings(&db)?, ["legura", "dark", "gold", "home"]);
        assert_eq!(schema(&db)?, previous_schema);
        Ok(())
    }
}
