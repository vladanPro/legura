//! Private, versioned block documents. Published page bodies are never written here.
use axonyx_runtime::{
    backend::{AxDataTransport, AxDatabaseDriver, AxEnv},
    native::{AxNativeError, AxNativeRegistry},
};
use rusqlite::{params, Connection, OpenFlags};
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

pub(crate) fn canonical_document(input: &str) -> Option<String> {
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
    let canonical = serde_json::to_string(&document).ok()?;
    (canonical.len() <= MAX_BYTES).then_some(canonical)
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

pub fn register(
    registry: &mut AxNativeRegistry,
    env: &AxEnv,
    base: &Path,
    enabled: bool,
) -> Result<(), AxNativeError> {
    registry.register("legura.bricktory.enabled", move |_: ()| {
        Ok::<_, ()>(enabled)
    })?;
    registry.register(
        "legura.bricktory.new_page",
        move |input: NewPageInput| match input.editor.as_str() {
            "pages" => Ok(NewPageDraft {
                body: input.body.ok_or(AxNativeError::Rejected)?,
                target: "/admin/pages".into(),
            }),
            "bricktory" if enabled => Ok(NewPageDraft {
                // The legacy column is nonempty; ordinary publishing rejects a blank body.
                body: " ".into(),
                target: format!("/admin/bricktory/{}", input.id),
            }),
            _ => Err(AxNativeError::Rejected),
        },
    )?;
    if !enabled {
        return registry.register("legura.bricktory.save", |_: SaveDraft| {
            Err::<SaveResult, _>(AxNativeError::Rejected)
        });
    }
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
    let path = base
        .join(path)
        .canonicalize()
        .map_err(|_| AxNativeError::Rejected)?;
    registry.register("legura.bricktory.save", move |input: SaveDraft| {
        let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|_| AxNativeError::Rejected)?;
        db.busy_timeout(Duration::from_secs(5))
            .map_err(|_| AxNativeError::Rejected)?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;")
            .map_err(|_| AxNativeError::Rejected)?;
        save(&db, input)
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
