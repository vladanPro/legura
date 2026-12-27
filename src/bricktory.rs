//! Versioned block drafts and publication snapshots, independent of the plain page body.
use axonyx_runtime::{
    backend::{AxDataTransport, AxDatabaseDriver, AxEnv},
    native::{AxNativeError, AxNativeRegistry},
};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{path::Path, time::Duration};

const MAX_BYTES: usize = 12_000;
const MAX_BLOCKS: usize = 20;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u8,
    blocks: Vec<Block>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Block {
    Heading { text: String },
    Text { text: String },
}

impl Block {
    fn text(&self) -> &str {
        match self {
            Self::Heading { text } | Self::Text { text } => text,
        }
    }
}

fn parse_document(input: &str) -> Option<Document> {
    if input.len() > MAX_BYTES {
        return None;
    }
    let document: Document = serde_json::from_str(input).ok()?;
    if document.version != 1 || document.blocks.len() > MAX_BLOCKS {
        return None;
    }
    for block in &document.blocks {
        let (text, limit) = match block {
            Block::Heading { text } => (text, 160),
            Block::Text { text } => (text, 2000),
        };
        if text.encode_utf16().count() > limit || text.contains('\0') {
            return None;
        }
    }
    Some(document)
}

pub(crate) fn canonical_document(input: &str) -> Option<String> {
    let canonical = serde_json::to_string(&parse_document(input)?).ok()?;
    (canonical.len() <= MAX_BYTES).then_some(canonical)
}

pub(crate) fn is_publishable_document(input: &str) -> bool {
    parse_document(input).is_some_and(|doc| {
        doc.blocks
            .iter()
            .any(|block| !block.text().trim().is_empty())
    })
}

#[derive(Deserialize, Serialize)]
struct PublicLayout {
    blocks: Vec<Block>,
    excerpt: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicLayoutInput {
    document: String,
    fallback: String,
}

fn public_layout(input: PublicLayoutInput) -> PublicLayout {
    let mut blocks =
        parse_document(&input.document).map_or_else(Vec::new, |document| document.blocks);
    blocks.retain(|block| !block.text().trim().is_empty());
    let excerpt = if blocks.is_empty() {
        input.fallback
    } else {
        blocks
            .iter()
            .map(|block| block.text().trim())
            .collect::<Vec<_>>()
            .join(" ")
    };
    PublicLayout { blocks, excerpt }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveDraft {
    actor_id: String,
    page_id: String,
    document: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewPageInput {
    editor: String,
    id: String,
    body: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct NewPageDraft {
    body: String,
    target: String,
}

#[derive(Deserialize, Serialize)]
struct SaveResult {
    valid: bool,
    saved: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishDraft {
    actor_id: String,
    page_id: String,
    expected_document: String,
}

#[derive(Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum PublishResult {
    Unavailable,
    Empty,
    Stale,
    Published,
}

fn save(db: &Connection, input: SaveDraft) -> Result<SaveResult, AxNativeError> {
    let Some(document) = canonical_document(&input.document) else {
        return Ok(SaveResult {
            valid: false,
            saved: false,
        });
    };
    let changed = db.execute(
        "INSERT INTO legura_bricktory_drafts(page_id, document)
         SELECT id, ?3 FROM legura_pages
         WHERE id = ?1 AND trashed = 0
           AND EXISTS (SELECT 1 FROM legura_users WHERE id = ?2 AND status = 'active' AND role IN ('admin', 'editor'))
         ON CONFLICT(page_id) DO UPDATE SET document = excluded.document",
        params![input.page_id, input.actor_id, document],
    ).map_err(|_| AxNativeError::Rejected)?;
    Ok(SaveResult {
        valid: true,
        saved: changed == 1,
    })
}

#[cfg(test)]
fn publish(db: &mut Connection, input: PublishDraft) -> rusqlite::Result<PublishResult> {
    publish_guarded(db, input, None)
}

fn publish_guarded(
    db: &mut Connection,
    input: PublishDraft,
    fallback: Option<bool>,
) -> rusqlite::Result<PublishResult> {
    let transaction = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(default) = fallback {
        if !crate::plugins::bricktory_enabled(&transaction, default)? {
            return Ok(PublishResult::Unavailable);
        }
    }
    let draft: Option<Option<String>> = transaction.query_row(
        "SELECT draft.document FROM legura_pages AS page
         LEFT JOIN legura_bricktory_drafts AS draft ON draft.page_id = page.id
         WHERE page.id = ?1 AND page.trashed = 0
           AND EXISTS (SELECT 1 FROM legura_users WHERE id = ?2 AND status = 'active' AND role IN ('admin', 'editor'))",
        params![input.page_id, input.actor_id], |row| row.get(0),
    ).optional()?;
    let document = match draft {
        None => return Ok(PublishResult::Unavailable),
        Some(None) => return Ok(PublishResult::Empty),
        Some(Some(document)) => document,
    };
    if document != input.expected_document {
        return Ok(PublishResult::Stale);
    }
    if !is_publishable_document(&document) {
        return Ok(PublishResult::Empty);
    }
    transaction.execute(
        "INSERT INTO legura_bricktory_publications(page_id, document) VALUES (?1, ?2)
         ON CONFLICT(page_id) DO UPDATE SET document = excluded.document",
        params![input.page_id, document],
    )?;
    transaction.execute(
        "UPDATE legura_pages SET status = 'published' WHERE id = ?1",
        [&input.page_id],
    )?;
    transaction.commit()?;
    Ok(PublishResult::Published)
}

pub(crate) fn open_database(path: &Path) -> Result<Connection, AxNativeError> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|_| AxNativeError::Rejected)?;
    db.busy_timeout(Duration::from_secs(5))
        .map_err(|_| AxNativeError::Rejected)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;")
        .map_err(|_| AxNativeError::Rejected)?;
    Ok(db)
}

pub fn register(
    registry: &mut AxNativeRegistry,
    env: &AxEnv,
    base: &Path,
    enabled: bool,
) -> Result<(), AxNativeError> {
    let database = if env.value("DB_URL").is_ok() {
        Some(database_path(env, base)?)
    } else {
        None
    };
    let availability_path = database.clone();
    registry.register(
        "legura.bricktory.enabled",
        move |_: ()| match &availability_path {
            Some(path) => crate::plugins::bricktory_enabled(&open_database(path)?, enabled)
                .map_err(|_| AxNativeError::Rejected),
            None => Ok(false),
        },
    )?;
    registry.register(
        "legura.bricktory.public_layout",
        |input: PublicLayoutInput| Ok::<_, ()>(public_layout(input)),
    )?;
    registry.register("legura.bricktory.is_publishable", |document: String| {
        Ok::<_, ()>(is_publishable_document(&document))
    })?;
    let creation_path = database.clone();
    registry.register(
        "legura.bricktory.new_page",
        move |input: NewPageInput| match input.editor.as_str() {
            "pages" => Ok(NewPageDraft {
                body: input.body.ok_or(AxNativeError::Rejected)?,
                target: "/admin/pages".into(),
            }),
            "bricktory"
                if creation_path.as_ref().is_some_and(|path| {
                    open_database(path)
                        .and_then(|db| {
                            crate::plugins::bricktory_enabled(&db, enabled)
                                .map_err(|_| AxNativeError::Rejected)
                        })
                        .unwrap_or(false)
                }) =>
            {
                Ok(NewPageDraft {
                    // The legacy column is nonempty; ordinary publishing rejects a blank body.
                    body: " ".into(),
                    target: format!("/admin/bricktory/{}", input.id),
                })
            }
            _ => Err(AxNativeError::Rejected),
        },
    )?;
    let Some(path) = database else {
        registry.register("legura.bricktory.publish", |_: PublishDraft| {
            Err::<PublishResult, _>(AxNativeError::Rejected)
        })?;
        return registry.register("legura.bricktory.save", |_: SaveDraft| {
            Err::<SaveResult, _>(AxNativeError::Rejected)
        });
    };
    let publication_path = path.clone();
    registry.register("legura.bricktory.publish", move |input: PublishDraft| {
        publish_guarded(&mut open_database(&publication_path)?, input, Some(enabled))
            .map_err(|_| AxNativeError::Rejected)
    })?;
    registry.register("legura.bricktory.save", move |input: SaveDraft| {
        let mut db = open_database(&path)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| AxNativeError::Rejected)?;
        if !crate::plugins::bricktory_enabled(&tx, enabled).map_err(|_| AxNativeError::Rejected)? {
            return Err(AxNativeError::Rejected);
        }
        let result = save(&tx, input)?;
        tx.commit().map_err(|_| AxNativeError::Rejected)?;
        Ok(result)
    })
}

pub(crate) fn database_path(env: &AxEnv, base: &Path) -> Result<std::path::PathBuf, AxNativeError> {
    let config = env.database_config().map_err(|_| AxNativeError::Rejected)?;
    if config.driver != AxDatabaseDriver::Sqlite || config.transport != AxDataTransport::Direct {
        return Err(AxNativeError::Rejected);
    }
    let path = config
        .url
        .as_deref()
        .and_then(|url| {
            url.strip_prefix("sqlite://")
                .or_else(|| url.strip_prefix("sqlite:"))
        })
        .ok_or(AxNativeError::Rejected)?;
    base.join(path)
        .canonicalize()
        .map_err(|_| AxNativeError::Rejected)
}

pub fn register_postgres(
    registry: &mut AxNativeRegistry,
    db: crate::postgres_local::Database,
    fallback: bool,
) -> Result<(), AxNativeError> {
    use crate::{
        plugins::pg_enabled,
        postgres_local::{active_role, rejected},
    };
    let availability = db.clone();
    registry.register("legura.bricktory.enabled", move |_: ()| {
        pg_enabled(&mut *availability.connect()?, "bricktory", fallback).map_err(rejected)
    })?;
    registry.register(
        "legura.bricktory.public_layout",
        |input: PublicLayoutInput| Ok::<_, ()>(public_layout(input)),
    )?;
    registry.register("legura.bricktory.is_publishable", |document: String| {
        Ok::<_, ()>(is_publishable_document(&document))
    })?;
    let creation = db.clone();
    registry.register(
        "legura.bricktory.new_page",
        move |input: NewPageInput| match input.editor.as_str() {
            "pages" => Ok(NewPageDraft {
                body: input.body.ok_or(AxNativeError::Rejected)?,
                target: "/admin/pages".into(),
            }),
            "bricktory"
                if pg_enabled(&mut *creation.connect()?, "bricktory", fallback)
                    .map_err(rejected)? =>
            {
                Ok(NewPageDraft {
                    body: " ".into(),
                    target: format!("/admin/bricktory/{}", input.id),
                })
            }
            _ => Err(AxNativeError::Rejected),
        },
    )?;
    let drafts = db.clone();
    registry.register("legura.bricktory.save", move |input: SaveDraft| {
        let mut connection = drafts.connect()?;
        let mut tx = connection.transaction().map_err(rejected)?;
        tx.batch_execute("LOCK TABLE legura_plugins IN SHARE MODE").map_err(rejected)?;
        if !pg_enabled(&mut tx, "bricktory", fallback).map_err(rejected)? { return Err(AxNativeError::Rejected); }
        let Some(document) = canonical_document(&input.document) else { return Ok(SaveResult { valid: false, saved: false }); };
        let can_edit = active_role(&mut tx, &input.actor_id, true).map_err(rejected)?.as_deref().is_some_and(crate::authorization::allows_content);
        if !can_edit || tx.query_opt("SELECT 1 FROM legura_pages WHERE id=$1 AND trashed=0 FOR UPDATE", &[&input.page_id]).map_err(rejected)?.is_none() {
            return Ok(SaveResult { valid: true, saved: false });
        }
        tx.execute("INSERT INTO legura_bricktory_drafts(page_id,document) VALUES ($1,$2) ON CONFLICT(page_id) DO UPDATE SET document=excluded.document", &[&input.page_id,&document]).map_err(rejected)?;
        tx.commit().map_err(rejected)?;
        Ok(SaveResult { valid: true, saved: true })
    })?;
    registry.register("legura.bricktory.publish", move |input: PublishDraft| {
        let mut connection = db.connect()?;
        let mut tx = connection.transaction().map_err(rejected)?;
        tx.batch_execute("LOCK TABLE legura_plugins IN SHARE MODE").map_err(rejected)?;
        if !pg_enabled(&mut tx, "bricktory", fallback).map_err(rejected)?
            || !active_role(&mut tx, &input.actor_id, true).map_err(rejected)?.as_deref().is_some_and(crate::authorization::allows_content)
            || tx.query_opt("SELECT 1 FROM legura_pages WHERE id=$1 AND trashed=0 FOR UPDATE", &[&input.page_id]).map_err(rejected)?.is_none() {
            return Ok(PublishResult::Unavailable);
        }
        let Some(row) = tx.query_opt("SELECT document FROM legura_bricktory_drafts WHERE page_id=$1", &[&input.page_id]).map_err(rejected)? else { return Ok(PublishResult::Empty); };
        let document: String = row.get(0);
        if document != input.expected_document { return Ok(PublishResult::Stale); }
        if !is_publishable_document(&document) { return Ok(PublishResult::Empty); }
        tx.execute("INSERT INTO legura_bricktory_publications(page_id,document) VALUES ($1,$2) ON CONFLICT(page_id) DO UPDATE SET document=excluded.document", &[&input.page_id,&document]).map_err(rejected)?;
        tx.execute("UPDATE legura_pages SET status='published' WHERE id=$1", &[&input.page_id]).map_err(rejected)?;
        tx.commit().map_err(rejected)?;
        Ok::<_, AxNativeError>(PublishResult::Published)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_only_known_versions_and_bounded_plain_text_blocks() {
        assert!(canonical_document(
            r#"{"version":1,"blocks":[{"kind":"heading","text":"<b>Plain</b>"}]}"#
        )
        .is_some());
        assert!(canonical_document(r#"{"version":2,"blocks":[]}"#).is_none());
        assert!(
            canonical_document(r#"{"version":1,"blocks":[{"kind":"html","text":"x"}]}"#).is_none()
        );
        assert!(canonical_document(
            r#"{"version":1,"blocks":[{"kind":"text","text":"x","class":"y"}]}"#
        )
        .is_none());
        let oversized =
            serde_json::json!({"version":1,"blocks":[{"kind":"heading","text":"x".repeat(161)}]});
        assert!(canonical_document(&oversized.to_string()).is_none());
    }

    #[test]
    fn published_layout_is_readable_when_the_editor_is_disabled() -> Result<(), AxNativeError> {
        let mut registry = AxNativeRegistry::default();
        register(&mut registry, &AxEnv::new(), Path::new("."), false)?;
        let layout = registry.call(
            "legura.bricktory.public_layout",
            serde_json::json!({
                "document": r#"{"version":1,"blocks":[{"kind":"heading","text":"Published"},{"kind":"text","text":" "}]}"#,
                "fallback": "Old body",
            }),
        )?;
        assert_eq!(
            layout["blocks"],
            serde_json::json!([{"kind":"heading","text":"Published"}])
        );
        assert_eq!(layout["excerpt"], "Published");
        Ok(())
    }

    #[test]
    fn publication_copies_only_the_expected_saved_draft_and_updates_status_atomically(
    ) -> anyhow::Result<()> {
        let mut db = Connection::open_in_memory()?;
        db.execute_batch(
            "PRAGMA foreign_keys=ON;
             CREATE TABLE legura_pages(id TEXT PRIMARY KEY, trashed INTEGER, body TEXT, status TEXT);
             CREATE TABLE legura_users(id TEXT PRIMARY KEY, status TEXT, role TEXT);
             INSERT INTO legura_pages VALUES ('page', 0, 'original body', 'draft');
             INSERT INTO legura_users VALUES ('editor', 'active', 'editor'), ('reader', 'active', 'subscriber');",
        )?;
        db.execute_batch(include_str!(
            "../db/migrations/20261206000000_025_bricktory_drafts/up.sql"
        ))?;
        db.execute_batch(include_str!(
            "../db/migrations/20261206010000_026_bricktory_publications/up.sql"
        ))?;
        let original = r#"{"version":1,"blocks":[{"kind":"heading","text":"Public layout"}]}"#;
        let changed = r#"{"version":1,"blocks":[{"kind":"text","text":"Later private draft"}]}"#;
        let publish_input = |actor: &str, expected: &str| PublishDraft {
            actor_id: actor.into(),
            page_id: "page".into(),
            expected_document: expected.into(),
        };
        let save_input = |document: &str| SaveDraft {
            actor_id: "editor".into(),
            page_id: "page".into(),
            document: document.into(),
        };
        assert_eq!(
            publish(&mut db, publish_input("editor", ""))?,
            PublishResult::Empty
        );
        assert!(save(&db, save_input(original)).unwrap().saved);
        assert_eq!(
            publish(&mut db, publish_input("reader", original))?,
            PublishResult::Unavailable
        );
        assert_eq!(
            publish(&mut db, publish_input("editor", changed))?,
            PublishResult::Stale
        );
        db.execute_batch("CREATE TRIGGER reject_publish BEFORE UPDATE OF status ON legura_pages BEGIN SELECT RAISE(ABORT, 'test failure'); END;")?;
        assert!(publish(&mut db, publish_input("editor", original)).is_err());
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM legura_bricktory_publications",
                [],
                |row| row.get::<_, usize>(0)
            )?,
            0
        );
        db.execute_batch("DROP TRIGGER reject_publish;")?;
        assert_eq!(
            publish(&mut db, publish_input("editor", original))?,
            PublishResult::Published
        );
        assert!(save(&db, save_input(changed)).unwrap().saved);
        let stored: (String, String, String) = db.query_row(
            "SELECT page.status, page.body, pub.document FROM legura_pages page JOIN legura_bricktory_publications pub ON pub.page_id = page.id",
            [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        assert_eq!(
            stored,
            ("published".into(), "original body".into(), original.into())
        );
        assert_eq!(
            publish(&mut db, publish_input("editor", original))?,
            PublishResult::Stale
        );
        Ok(())
    }

    #[test]
    fn saving_checks_current_authority_and_rollback_preserves_drafts() -> anyhow::Result<()> {
        let mut db = Connection::open_in_memory()?;
        db.execute_batch(
            "PRAGMA foreign_keys=ON;
             CREATE TABLE legura_pages(id TEXT PRIMARY KEY, trashed INTEGER, body TEXT);
             CREATE TABLE legura_users(id TEXT PRIMARY KEY, status TEXT, role TEXT);
             INSERT INTO legura_pages VALUES ('page', 0, 'published body');
             INSERT INTO legura_users VALUES ('editor', 'active', 'editor'),
                 ('reader', 'active', 'subscriber'), ('disabled', 'disabled', 'admin');",
        )?;
        db.execute_batch(include_str!(
            "../db/migrations/20261206000000_025_bricktory_drafts/up.sql"
        ))?;
        let input = |actor: &str| SaveDraft {
            actor_id: actor.into(),
            page_id: "page".into(),
            document: r#"{"version":1,"blocks":[]}"#.into(),
        };
        for denied in ["reader", "disabled", "unknown"] {
            assert!(!save(&db, input(denied)).unwrap().saved);
        }
        assert!(save(&db, input("editor")).unwrap().saved);
        assert!(save(&db, input("editor")).unwrap().saved);
        let body: String = db.query_row("SELECT body FROM legura_pages", [], |row| row.get(0))?;
        assert_eq!(body, "published body");
        db.execute("UPDATE legura_pages SET trashed=1", [])?;
        assert!(!save(&db, input("editor")).unwrap().saved);
        {
            let tx = db.transaction()?;
            assert!(tx
                .execute_batch(include_str!(
                    "../db/migrations/20261206000000_025_bricktory_drafts/down.sql"
                ))
                .is_err());
        }
        let count: usize =
            db.query_row("SELECT count(*) FROM legura_bricktory_drafts", [], |row| {
                row.get(0)
            })?;
        assert_eq!(count, 1);
        db.execute("DELETE FROM legura_pages", [])?;
        let count: usize =
            db.query_row("SELECT count(*) FROM legura_bricktory_drafts", [], |row| {
                row.get(0)
            })?;
        assert_eq!(count, 0);
        db.execute_batch(include_str!(
            "../db/migrations/20261206000000_025_bricktory_drafts/down.sql"
        ))?;
        Ok(())
    }
}
