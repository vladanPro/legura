//! Spark's content settings boundary: current authority and activation on every call.
use crate::spark_seo::{resolve, SeoOptions};
use axonyx_runtime::{
    backend::AxEnv,
    native::{AxNativeError, AxNativeRegistry},
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Collection {
    Posts,
    Pages,
}

impl Collection {
    fn content(self) -> &'static str {
        match self {
            Self::Posts => "legura_posts",
            Self::Pages => "legura_pages",
        }
    }
    fn settings(self) -> &'static str {
        match self {
            Self::Posts => "legura_post_seo",
            Self::Pages => "legura_page_seo",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    actor_id: String,
    collection: Collection,
    content_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    actor_id: String,
    collection: Collection,
    content_id: String,
    options: SeoOptions,
}

#[derive(Default, Deserialize, Serialize)]
struct Settings {
    authorized: bool,
    available: bool,
    found: bool,
    valid: bool,
    values: SeoOptions,
    errors: BTreeMap<String, String>,
    location: String,
}

fn enabled(db: &Connection) -> rusqlite::Result<bool> {
    crate::plugins::plugin_enabled(db, "spark", false)
}

fn inspect(db: &Connection, input: &Selection) -> rusqlite::Result<Settings> {
    let role: Option<String> = db
        .query_row(
            "SELECT role FROM legura_users WHERE id=? AND status='active'",
            [&input.actor_id],
            |r| r.get(0),
        )
        .optional()?;
    let mut result = Settings {
        authorized: role
            .as_deref()
            .is_some_and(crate::authorization::allows_content),
        ..Settings::default()
    };
    if !result.authorized {
        return Ok(result);
    }
    result.available = enabled(db)?;
    if !result.available {
        return Ok(result);
    }
    result.found = db
        .prepare(&format!(
            "SELECT 1 FROM {} WHERE id=? AND trashed=0",
            input.collection.content()
        ))?
        .exists([&input.content_id])?;
    if !result.found {
        return Ok(result);
    }
    result.values = read_options(db, input.collection, &input.content_id)?;
    let collection = match input.collection {
        Collection::Posts => "posts",
        Collection::Pages => "pages",
    };
    let mut location = url::Url::parse("http://legura.invalid/").expect("fixed local URL");
    location
        .path_segments_mut()
        .expect("fixed URL supports path segments")
        .extend(["admin", "seo", collection, &input.content_id]);
    result.location = location.path().into();
    result.valid = true;
    Ok(result)
}

fn read_options(db: &Connection, collection: Collection, id: &str) -> rusqlite::Result<SeoOptions> {
    db.query_row(
        &format!(
            "SELECT title,description,noindex FROM {} WHERE content_id=?",
            collection.settings()
        ),
        [id],
        |row| {
            Ok(SeoOptions {
                title: row.get(0)?,
                description: row.get(1)?,
                noindex: row.get(2)?,
            })
        },
    )
    .optional()
    .map(|v| v.unwrap_or_default())
}

fn save(db: &mut Connection, input: Save) -> rusqlite::Result<Settings> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let selection = Selection {
        actor_id: input.actor_id,
        collection: input.collection,
        content_id: input.content_id,
    };
    let mut result = inspect(&tx, &selection)?;
    if !result.valid {
        return Ok(result);
    }
    let options = match input.options.clone().validate() {
        Ok(values) => values,
        Err(error) => {
            result.valid = false;
            result.values = input.options;
            result.errors = error
                .0
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect();
            return Ok(result);
        }
    };
    tx.execute(&format!("INSERT INTO {}(content_id,title,description,noindex) VALUES (?1,?2,?3,?4) ON CONFLICT(content_id) DO UPDATE SET title=excluded.title,description=excluded.description,noindex=excluded.noindex", selection.collection.settings()), params![selection.content_id, options.title, options.description, options.noindex])?;
    tx.commit()?;
    result.values = options;
    Ok(result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicSelection {
    collection: Collection,
    slug: String,
    excerpt: String,
}

#[derive(Deserialize, Serialize)]
struct Presentation {
    title: String,
    description: Option<String>,
    canonical: Option<String>,
    robots: Option<String>,
}

fn presentation(db: &Connection, input: PublicSelection) -> anyhow::Result<Option<Presentation>> {
    let row = db
        .query_row(
            &format!(
                "SELECT id,title FROM {} WHERE slug=? AND status='published' AND trashed=0",
                input.collection.content()
            ),
            [&input.slug],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    let Some((id, title)) = row else {
        return Ok(None);
    };
    let (site_title, address): (String, String) = db.query_row(
        "SELECT COALESCE(i.site_name,'Legura'),s.site_address FROM legura_general_settings s LEFT JOIN legura_installation i ON i.id=s.id WHERE s.id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let active = enabled(db)?;
    let options = if active {
        read_options(db, input.collection, &id)?
    } else {
        SeoOptions::default()
    };
    let metadata = resolve(&title, &site_title, &input.excerpt, options)?;
    let collection = match input.collection {
        Collection::Posts => crate::public_metadata::Collection::Posts,
        Collection::Pages => crate::public_metadata::Collection::Pages,
    };
    Ok(Some(Presentation {
        title: metadata.title,
        description: metadata.description,
        canonical: crate::public_metadata::content_canonical(&address, &collection, &input.slug),
        robots: active.then(|| metadata.robots.into()),
    }))
}

pub fn register(
    registry: &mut AxNativeRegistry,
    env: &AxEnv,
    base: &Path,
) -> Result<(), AxNativeError> {
    let path = crate::bricktory::database_path(env, base)?;
    let load_path = path.clone();
    registry.register("legura.spark.load", move |input: Selection| {
        inspect(&crate::bricktory::open_database(&load_path)?, &input)
            .map_err(|_| AxNativeError::Rejected)
    })?;
    let save_path = path.clone();
    registry.register("legura.spark.save", move |input: Save| {
        save(&mut crate::bricktory::open_database(&save_path)?, input)
            .map_err(|_| AxNativeError::Rejected)
    })?;
    let enabled_path = path.clone();
    registry.register("legura.spark.enabled", move |_: ()| {
        enabled(&crate::bricktory::open_database(&enabled_path)?)
            .map_err(|_| AxNativeError::Rejected)
    })?;
    registry.register(
        "legura.spark.presentation",
        move |input: PublicSelection| {
            presentation(&crate::bricktory::open_database(&path)?, input)
                .map_err(|_| AxNativeError::Rejected)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        for (_, up, _) in crate::database_contract::MIGRATIONS {
            db.execute_batch(up).unwrap();
        }
        db.execute_batch("INSERT INTO legura_users(id,email,role,status) VALUES ('admin','a@example.test','admin','active'),('editor','e@example.test','editor','active'),('subscriber','s@example.test','subscriber','active'),('disabled','d@example.test','admin','inactive'); INSERT INTO legura_installation(id,site_name,admin_id) VALUES (1,'Site','admin'); INSERT INTO legura_posts(id,title,slug,body,status) VALUES ('post','Story','story','Public excerpt','published'); INSERT INTO legura_pages(id,title,slug,body,status) VALUES ('page','About','about','About excerpt','draft'); UPDATE legura_general_settings SET site_address='https://example.test'; INSERT INTO legura_plugins VALUES ('spark',1);").unwrap();
        db
    }
    fn selection(actor: &str, collection: Collection, id: &str) -> Selection {
        Selection {
            actor_id: actor.into(),
            collection,
            content_id: id.into(),
        }
    }
    fn change(actor: &str, collection: Collection, id: &str) -> Save {
        Save {
            actor_id: actor.into(),
            collection,
            content_id: id.into(),
            options: SeoOptions {
                title: " Custom title ".into(),
                description: "Custom description".into(),
                noindex: true,
            },
        }
    }
    #[test]
    fn writes_recheck_authority_target_and_activation_without_changing_content() {
        let mut db = fixture();
        for actor in ["subscriber", "disabled", "missing"] {
            assert!(
                !save(&mut db, change(actor, Collection::Posts, "post"))
                    .unwrap()
                    .authorized
            );
        }
        assert!(
            !save(&mut db, change("admin", Collection::Posts, "missing"))
                .unwrap()
                .found
        );
        for (collection, id) in [(Collection::Posts, "post"), (Collection::Pages, "page")] {
            assert!(
                save(&mut db, change("editor", collection, id))
                    .unwrap()
                    .valid
            );
            assert_eq!(
                inspect(&db, &selection("admin", collection, id))
                    .unwrap()
                    .values
                    .title,
                "Custom title"
            );
        }
        db.execute("UPDATE legura_plugins SET enabled=0 WHERE id='spark'", [])
            .unwrap();
        assert!(
            !save(&mut db, change("editor", Collection::Posts, "post"))
                .unwrap()
                .available
        );
        assert!(
            !inspect(&db, &selection("editor", Collection::Posts, "post"))
                .unwrap()
                .available
        );
        assert_eq!(
            db.query_row("SELECT title FROM legura_post_seo", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "Custom title"
        );
        db.execute("UPDATE legura_plugins SET enabled=1 WHERE id='spark'", [])
            .unwrap();
        assert!(
            inspect(&db, &selection("editor", Collection::Posts, "post"))
                .unwrap()
                .values
                .noindex
        );
        assert_eq!(
            db.query_row("SELECT body FROM legura_posts WHERE id='post'", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            "Public excerpt"
        );
        db.execute(
            "UPDATE legura_posts SET status='draft',trashed=1 WHERE id='post'",
            [],
        )
        .unwrap();
        assert!(
            !save(&mut db, change("editor", Collection::Posts, "post"))
                .unwrap()
                .found
        );
    }
    #[test]
    fn invalid_settings_leave_saved_values_unchanged_and_deletion_cascades() {
        let mut db = fixture();
        save(&mut db, change("admin", Collection::Posts, "post")).unwrap();
        let mut input = change("admin", Collection::Posts, "post");
        input.options.title = "x".repeat(161);
        let result = save(&mut db, input).unwrap();
        assert!(!result.valid);
        assert!(result.errors.contains_key("title"));
        assert_eq!(
            read_options(&db, Collection::Posts, "post").unwrap().title,
            "Custom title"
        );
        db.execute("DELETE FROM legura_posts WHERE id='post'", [])
            .unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM legura_post_seo", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
    #[test]
    fn public_metadata_uses_overrides_only_when_active_and_never_returns_drafts() {
        let mut db = fixture();
        save(&mut db, change("editor", Collection::Posts, "post")).unwrap();
        let read = |db: &Connection| {
            presentation(
                db,
                PublicSelection {
                    collection: Collection::Posts,
                    slug: "story".into(),
                    excerpt: "Public excerpt".into(),
                },
            )
            .unwrap()
        };
        let metadata = read(&db).unwrap();
        assert_eq!(metadata.title, "Custom title");
        assert_eq!(metadata.robots.as_deref(), Some("noindex, follow"));
        assert_eq!(
            metadata.canonical.as_deref(),
            Some("https://example.test/posts/story")
        );
        assert!(!crate::spark_seo::sitemap(&db, "https://example.test")
            .unwrap()
            .contains("/posts/story"));
        db.execute("UPDATE legura_plugins SET enabled=0 WHERE id='spark'", [])
            .unwrap();
        let metadata = read(&db).unwrap();
        assert_eq!(metadata.title, "Story | Site");
        assert_eq!(metadata.robots, None);
        assert!(crate::spark_seo::sitemap(&db, "https://example.test")
            .unwrap()
            .contains("/posts/story"));
        db.execute("UPDATE legura_posts SET status='draft' WHERE id='post'", [])
            .unwrap();
        assert!(read(&db).is_none());
    }
    #[test]
    fn migration_preserves_old_choices_and_refuses_lossy_rollback() {
        let mut db = Connection::open_in_memory().unwrap();
        for (_, up, _) in &crate::database_contract::MIGRATIONS[..28] {
            db.execute_batch(up).unwrap();
        }
        db.execute("INSERT INTO legura_plugins VALUES ('bricktory',0)", [])
            .unwrap();
        let (_, up, down) = crate::database_contract::MIGRATIONS[28];
        db.execute_batch(up).unwrap();
        assert!(!db
            .query_row(
                "SELECT enabled FROM legura_plugins WHERE id='bricktory'",
                [],
                |r| r.get::<_, bool>(0)
            )
            .unwrap());
        db.execute("INSERT INTO legura_plugins VALUES ('spark',0)", [])
            .unwrap();
        let tx = db.transaction().unwrap();
        assert!(tx.execute_batch(down).is_err());
        tx.rollback().unwrap();
        db.execute("DELETE FROM legura_plugins WHERE id='spark'", [])
            .unwrap();
        db.execute_batch(down).unwrap();
        assert!(!db
            .query_row("SELECT enabled FROM legura_plugins", [], |r| r
                .get::<_, bool>(0))
            .unwrap());
    }

    #[test]
    fn persisted_settings_survive_a_database_backup_and_reopen() -> anyhow::Result<()> {
        let mut db = fixture();
        save(&mut db, change("editor", Collection::Posts, "post"))?;
        save(&mut db, change("editor", Collection::Pages, "page"))?;
        let path = std::env::temp_dir().join(format!(
            "legura-spark-{}-{}.db",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        db.backup("main", &path, None)?;
        drop(db);
        let recovered =
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        for (collection, id) in [(Collection::Posts, "post"), (Collection::Pages, "page")] {
            let saved = inspect(&recovered, &selection("editor", collection, id))?;
            assert!(saved.valid && saved.values.noindex);
            assert_eq!(saved.values.title, "Custom title");
        }
        drop(recovered);
        std::fs::remove_file(path)?;
        Ok(())
    }
}
