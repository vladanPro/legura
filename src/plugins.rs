//! Activation of built-in modules; never loads executable code from an upload.
use axonyx_runtime::native::{AxNativeError, AxNativeRegistry};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

struct PluginDefinition {
    id: &'static str,
    title: &'static str,
    description: &'static str,
    workspace: &'static str,
    details: &'static str,
    permissions: &'static str,
    preview: &'static str,
    preview_alt: &'static str,
}

const BUILTIN_PLUGINS: &[PluginDefinition] = &[PluginDefinition {
    id: "bricktory",
    title: "Bricktory",
    description:
        "Build page layouts with Heading and Text blocks. This is an experimental built-in editor.",
    workspace: "/admin/bricktory",
    details: "Create a page with Heading and Text blocks, reorder them and preview the layout as you work. Save a private draft before publishing. A later private edit does not replace the published layout until you publish again.",
    permissions: "Administrators can activate this tool. Administrators and Editors can edit page layouts. Subscribers cannot use the editor.",
    preview: "/plugins/bricktory-preview.jpg",
    preview_alt: "Bricktory workspace with Heading and Text blocks beside the live page preview",
}, PluginDefinition {
    id: "spark",
    title: "Spark SEO",
    description: "Set search titles and descriptions for the homepage, posts and pages.",
    workspace: "/admin/seo",
    details: "Save an optional SEO title and description for the homepage, an existing post or a page. Blank fields inherit defaults. Spark adds social sharing metadata for posts and pages and serves /sitemap.xml when the public Site address is configured. Noindex excludes a post or page from the sitemap and asks search engines not to index it; it does not make that content private.",
    permissions: "Administrators activate Spark and manage homepage SEO. Active Administrators and Editors can edit SEO for posts and pages. Subscribers cannot read or change these settings.",
    preview: "",
    preview_alt: "",
}];

fn is_known(id: &str) -> bool {
    BUILTIN_PLUGINS.iter().any(|plugin| plugin.id == id)
}

pub(crate) fn plugin_enabled(db: &Connection, id: &str, fallback: bool) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT enabled FROM legura_plugins WHERE id=?1",
        [id],
        |row| row.get(0),
    )
    .optional()
    .map(|value| value.unwrap_or(id == "bricktory" && fallback))
}

#[derive(Deserialize, Serialize)]
struct PluginEntry {
    id: String,
    title: String,
    description: String,
    workspace: String,
    enabled: bool,
    action_label: String,
    details: String,
    permissions: String,
    preview: String,
    preview_alt: String,
}

#[derive(Deserialize, Serialize)]
struct PluginCatalog {
    legura_version: String,
    bricktory: bool,
    entries: Vec<PluginEntry>,
}

fn catalog(db: &Connection, fallback: bool) -> rusqlite::Result<PluginCatalog> {
    catalog_with(|id| plugin_enabled(db, id, fallback))
}

fn catalog_with<E>(
    mut get_enabled: impl FnMut(&str) -> Result<bool, E>,
) -> Result<PluginCatalog, E> {
    let entries = BUILTIN_PLUGINS
        .iter()
        .map(|definition| {
            let enabled = get_enabled(definition.id)?;
            Ok(PluginEntry {
                id: definition.id.into(),
                title: definition.title.into(),
                description: definition.description.into(),
                workspace: definition.workspace.into(),
                details: definition.details.into(),
                permissions: definition.permissions.into(),
                preview: definition.preview.into(),
                preview_alt: definition.preview_alt.into(),
                enabled,
                action_label: format!(
                    "{} {}",
                    if enabled { "Disable" } else { "Enable" },
                    definition.title
                ),
            })
        })
        .collect::<Result<Vec<_>, E>>()?;
    Ok(PluginCatalog {
        legura_version: env!("CARGO_PKG_VERSION").into(),
        bricktory: entries
            .iter()
            .any(|entry| entry.id == "bricktory" && entry.enabled),
        entries,
    })
}

pub(crate) fn pg_enabled(
    db: &mut impl postgres::GenericClient,
    id: &str,
    fallback: bool,
) -> Result<bool, postgres::Error> {
    Ok(db
        .query_opt("SELECT enabled FROM legura_plugins WHERE id=$1", &[&id])?
        .map_or(id == "bricktory" && fallback, |row| {
            row.get::<_, i32>(0) == 1
        }))
}

pub fn register_postgres(
    registry: &mut AxNativeRegistry,
    db: crate::postgres_local::Database,
    fallback: bool,
) -> Result<(), AxNativeError> {
    use crate::postgres_local::{active_role, rejected};
    let catalog_db = db.clone();
    registry.register("legura.plugins.catalog", move |_: ()| {
        let mut connection = catalog_db.connect()?;
        catalog_with(|id| pg_enabled(&mut *connection, id, fallback)).map_err(rejected)
    })?;
    registry.register("legura.plugins.is_known", |id: String| {
        Ok::<_, AxNativeError>(is_known(&id))
    })?;
    let details_db = db.clone();
    registry.register("legura.plugins.detail", move |id: String| {
        let mut connection = details_db.connect()?;
        let catalog =
            catalog_with(|id| pg_enabled(&mut *connection, id, fallback)).map_err(rejected)?;
        Ok::<_, AxNativeError>(catalog.entries.into_iter().find(|entry| entry.id == id))
    })?;
    registry.register("legura.plugins.set_enabled", move |input: SetEnabled| {
        if !is_known(&input.plugin) { return Ok(false); }
        let mut connection = db.connect()?;
        let mut tx = connection.transaction().map_err(rejected)?;
        if active_role(&mut tx, &input.actor_id, true).map_err(rejected)?.as_deref() != Some("admin") { return Ok(false); }
        tx.execute("INSERT INTO legura_plugins(id,enabled) VALUES ($1,$2) ON CONFLICT(id) DO UPDATE SET enabled=excluded.enabled", &[&input.plugin, &i32::from(input.enabled)]).map_err(rejected)?;
        tx.commit().map_err(rejected)?;
        Ok::<_, AxNativeError>(true)
    })
}

pub(crate) fn bricktory_enabled(db: &Connection, fallback: bool) -> rusqlite::Result<bool> {
    plugin_enabled(db, "bricktory", fallback)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetEnabled {
    actor_id: String,
    plugin: String,
    enabled: bool,
}

fn set_enabled(db: &mut Connection, input: SetEnabled) -> rusqlite::Result<bool> {
    if !is_known(&input.plugin) {
        return Ok(false);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let changed = tx.execute(
        "INSERT INTO legura_plugins(id, enabled)
         SELECT ?1, ?2 WHERE EXISTS (
           SELECT 1 FROM legura_users WHERE id=?3 AND status='active' AND role='admin')
         ON CONFLICT(id) DO UPDATE SET enabled=excluded.enabled",
        params![input.plugin, input.enabled, input.actor_id],
    )?;
    tx.commit()?;
    Ok(changed == 1)
}

pub fn register(
    registry: &mut AxNativeRegistry,
    env: &axonyx_runtime::backend::AxEnv,
    base: &std::path::Path,
    bricktory_default: bool,
) -> Result<(), AxNativeError> {
    let path = crate::bricktory::database_path(env, base)?;
    let catalog_path = path.clone();
    registry.register("legura.plugins.catalog", move |_: ()| {
        catalog(
            &crate::bricktory::open_database(&catalog_path)?,
            bricktory_default,
        )
        .map_err(|_| AxNativeError::Rejected)
    })?;
    registry.register("legura.plugins.is_known", |id: String| {
        Ok::<_, AxNativeError>(is_known(&id))
    })?;
    let details_path = path.clone();
    registry.register("legura.plugins.detail", move |id: String| {
        let catalog = catalog(
            &crate::bricktory::open_database(&details_path)?,
            bricktory_default,
        )
        .map_err(|_| AxNativeError::Rejected)?;
        Ok::<_, AxNativeError>(catalog.entries.into_iter().find(|entry| entry.id == id))
    })?;
    registry.register("legura.plugins.set_enabled", move |input: SetEnabled| {
        set_enabled(&mut crate::bricktory::open_database(&path)?, input)
            .map_err(|_| AxNativeError::Rejected)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_only_lists_bundled_tools_and_reads_current_activation() -> anyhow::Result<()> {
        let db = Connection::open_in_memory()?;
        assert!(catalog(&db, true).is_err());
        db.execute_batch(include_str!(
            "../db/migrations/20261212000000_028_plugins/up.sql"
        ))?;
        let initial = catalog(&db, false)?;
        assert_eq!(initial.legura_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(initial.entries.len(), 2);
        assert_eq!(initial.entries[1].id, "spark");
        assert!(!initial.entries[1].enabled);
        let entry = &initial.entries[0];
        assert_eq!(entry.id, "bricktory");
        assert_eq!(entry.title, "Bricktory");
        assert_eq!(entry.workspace, "/admin/bricktory");
        assert_eq!(entry.preview, "/plugins/bricktory-preview.jpg");
        assert_eq!(
            image::guess_format(include_bytes!("../public/plugins/bricktory-preview.jpg"))?,
            image::ImageFormat::Jpeg,
        );
        assert!(
            !entry.details.is_empty()
                && !entry.permissions.is_empty()
                && !entry.preview_alt.is_empty()
        );
        assert_eq!(entry.action_label, "Enable Bricktory");
        assert!(!initial.bricktory);
        assert!(catalog(&db, true)?.bricktory);
        for id in ["sterling", "unknown", "Bricktory", "../bricktory", ""] {
            assert!(!is_known(id));
        }
        assert!(is_known("bricktory"));
        assert_eq!(
            db.query_row("SELECT count(*) FROM legura_plugins", [], |row| row
                .get::<_, usize>(0))?,
            0
        );
        db.execute("INSERT INTO legura_plugins VALUES ('bricktory', 0)", [])?;
        assert!(!catalog(&db, true)?.bricktory);
        db.execute("UPDATE legura_plugins SET enabled=1", [])?;
        let enabled = catalog(&db, false)?;
        assert!(enabled.bricktory);
        assert_eq!(enabled.entries[0].action_label, "Disable Bricktory");
        Ok(())
    }

    #[test]
    fn rollback_refuses_to_discard_an_activation_choice() -> rusqlite::Result<()> {
        let mut db = Connection::open_in_memory()?;
        let up = include_str!("../db/migrations/20261212000000_028_plugins/up.sql");
        let down = include_str!("../db/migrations/20261212000000_028_plugins/down.sql");
        db.execute_batch(up)?;
        db.execute_batch(down)?;
        db.execute_batch(up)?;
        db.execute("INSERT INTO legura_plugins VALUES ('bricktory', 0)", [])?;
        let tx = db.transaction()?;
        assert!(tx.execute_batch(down).is_err());
        tx.rollback()?;
        assert!(!bricktory_enabled(&db, true)?);
        Ok(())
    }

    #[test]
    fn activation_is_persisted_admin_only_and_unknown_plugins_are_rejected() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE legura_users(id TEXT, status TEXT, role TEXT);
            INSERT INTO legura_users VALUES ('admin','active','admin'),
            ('editor','active','editor'), ('disabled','disabled','admin');",
        )
        .unwrap();
        db.execute_batch(include_str!(
            "../db/migrations/20261212000000_028_plugins/up.sql"
        ))
        .unwrap();
        let change = |actor: &str, plugin: &str, enabled| SetEnabled {
            actor_id: actor.into(),
            plugin: plugin.into(),
            enabled,
        };
        assert!(bricktory_enabled(&db, true).unwrap());
        assert!(!bricktory_enabled(&db, false).unwrap());
        for actor in ["editor", "disabled", "missing"] {
            assert!(!set_enabled(&mut db, change(actor, "bricktory", true)).unwrap());
        }
        assert!(!set_enabled(&mut db, change("admin", "unknown", true)).unwrap());
        assert!(set_enabled(&mut db, change("admin", "bricktory", true)).unwrap());
        assert!(bricktory_enabled(&db, false).unwrap());
        assert!(set_enabled(&mut db, change("admin", "bricktory", false)).unwrap());
        assert!(!bricktory_enabled(&db, true).unwrap());
        db.execute(
            "UPDATE legura_users SET status='disabled' WHERE id='admin'",
            [],
        )
        .unwrap();
        assert!(!set_enabled(&mut db, change("admin", "bricktory", true)).unwrap());
        assert!(!bricktory_enabled(&db, true).unwrap());
    }

    #[test]
    fn registered_editor_rechecks_activation_without_restart_and_keeps_content(
    ) -> anyhow::Result<()> {
        use axonyx_runtime::backend::AxEnv;
        use serde_json::json;
        let path = std::env::temp_dir().join(format!(
            "legura-plugins-{}-{}.db",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let mut db = Connection::open(&path)?;
        for (_, up, _) in crate::database_contract::MIGRATIONS {
            db.execute_batch(up)?;
        }
        db.execute_batch("INSERT INTO legura_users(id,email,role,status) VALUES ('admin','admin@example.test','admin','active');
            INSERT INTO legura_pages(id,title,slug,body,status) VALUES ('page','Page','page','Original body','draft');")?;
        let env = AxEnv::new()
            .with_secret("db_dialect", "sqlite")
            .with_secret("db_transport", "direct")
            .with_secret("db_url", format!("sqlite://{}", path.to_string_lossy()));
        let mut registry = AxNativeRegistry::default();
        crate::bricktory::register(&mut registry, &env, std::path::Path::new("."), false)?;
        register(&mut registry, &env, std::path::Path::new("."), false)?;
        assert_eq!(
            registry.call("legura.plugins.detail", json!("sterling"))?,
            serde_json::Value::Null
        );
        assert_eq!(
            registry.call("legura.plugins.detail", json!("bricktory"))?["title"],
            "Bricktory"
        );
        assert_eq!(
            registry.call("legura.plugins.is_known", json!("sterling"))?,
            false
        );
        assert_eq!(
            registry.call("legura.plugins.catalog", json!(null))?["entries"][0]["enabled"],
            false
        );
        let toggle = |enabled| SetEnabled {
            actor_id: "admin".into(),
            plugin: "bricktory".into(),
            enabled,
        };
        assert_eq!(
            registry.call("legura.bricktory.enabled", json!(null))?,
            false
        );
        assert_eq!(
            registry.call(
                "legura.plugins.set_enabled",
                json!({"actor_id":"admin","plugin":"bricktory","enabled":true})
            )?,
            true
        );
        assert_eq!(
            registry.call("legura.plugins.catalog", json!(null))?["entries"][0]["enabled"],
            true
        );
        assert_eq!(
            registry.call("legura.bricktory.enabled", json!(null))?,
            true
        );
        let document = r#"{"version":1,"blocks":[{"kind":"text","text":"Published layout"}]}"#;
        let saved = registry.call(
            "legura.bricktory.save",
            json!({"actor_id":"admin","page_id":"page","document":document}),
        )?;
        assert_eq!(saved["saved"], true);
        assert_eq!(
            registry.call(
                "legura.bricktory.publish",
                json!({"actor_id":"admin","page_id":"page","expected_document":document})
            )?,
            "published"
        );
        assert!(set_enabled(&mut db, toggle(false))?);
        assert_eq!(
            registry.call("legura.bricktory.enabled", json!(null))?,
            false
        );
        assert!(registry
            .call(
                "legura.bricktory.save",
                json!({"actor_id":"admin","page_id":"page","document":document})
            )
            .is_err());
        assert_eq!(
            registry.call(
                "legura.bricktory.publish",
                json!({"actor_id":"admin","page_id":"page","expected_document":document})
            )?,
            "unavailable"
        );
        assert_eq!(
            registry.call(
                "legura.bricktory.public_layout",
                json!({"document":document,"fallback":"Original body"})
            )?["excerpt"],
            "Published layout"
        );
        let body: String =
            db.query_row("SELECT body FROM legura_pages WHERE id='page'", [], |r| {
                r.get(0)
            })?;
        assert_eq!(body, "Original body");
        assert!(set_enabled(&mut db, toggle(true))?);
        let draft: String = db.query_row(
            "SELECT document FROM legura_bricktory_drafts WHERE page_id='page'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(draft, document);
        drop(registry);
        drop(db);
        std::fs::remove_file(path)?;
        Ok(())
    }
}
