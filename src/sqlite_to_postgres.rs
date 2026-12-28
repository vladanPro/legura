//! Copy a supported SQLite installation into a new local PostgreSQL database.
use crate::{
    backup_archive::with_sqlite_snapshot,
    database_contract::{
        embedded_migrations, migration_hash, validate, validate_current, validate_rehearsal_schema,
    },
    postgres_recovery::{config, create_file, new_dir, valid_database_name},
    storage::{LocalStorage, ObjectKey, ObjectRef, ObjectStorage, StoreId, MAX_OBJECT_BYTES},
};
use anyhow::{ensure, Context, Result};
use axonyx_runtime::backend::{runtime_from_env, AxEnv, AxMigration, AxMigrationExecutor};
use postgres::{
    types::{ToSql, Type},
    NoTls, Transaction,
};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, io::Write, path::Path};

const UP: &str = include_str!("../db/postgres-migrations/20261214000000_001_baseline/up.sql");
const DOWN: &str = include_str!("../db/postgres-migrations/20261214000000_001_baseline/down.sql");
const MAX_OBJECTS: u64 = 10_000;
const MAX_MEDIA_BYTES: u64 = 8 * 1024 * 1024 * 1024;

// Dependency order. No source identifiers, SQL, sessions or migration ledger are imported.
const TABLES: &[(&str, &str)] = &[
    ("legura_users", "id,email,role,status,session_generation"),
    ("legura_credentials", "user_id,email,password_hash"),
    ("legura_installation", "id,site_name,admin_id,starter"),
    ("legura_posts", "id,title,slug,body,status,content_format,content_document,trashed,created_by,created_at"),
    ("legura_pages", "id,title,slug,body,status,trashed"),
    ("legura_media", "id,store_id,content_type,byte_size,width,height,sha256"),
    ("legura_post_images", "post_id,media_id,alt"),
    ("legura_public_theme", "id,theme,color_mode,palette,homepage_page_id"),
    ("legura_languages", "id,admin_language,site_language,interface_language,interface_switcher"),
    ("legura_general_settings", "id,tagline,site_icon,legura_url,site_address,admin_email,timezone,date_format,time_format,week_start,site_icon_media_id"),
    ("legura_menus", "id,name"),
    ("legura_menu_items", "menu_id,page_id,position,visible"),
    ("legura_menu_routes", "menu_id,target,position,visible"),
    ("legura_menu_locations", "location,menu_id"),
    ("legura_categories", "id,name,slug"),
    ("legura_post_categories", "post_id,category_id"),
    ("legura_bricktory_drafts", "page_id,document"),
    ("legura_bricktory_publications", "page_id,document"),
    ("legura_plugins", "id,enabled"),
    ("legura_post_seo", "content_id,title,description,noindex"),
    ("legura_page_seo", "content_id,title,description,noindex"),
    ("legura_home_seo", "id,title,description"),
];

#[derive(Serialize)]
pub struct MigrationReport {
    pub sqlite_migrations_on_copy: usize,
    pub tables: usize,
    pub rows: u64,
    pub media_objects: u64,
}

fn open_source(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")?;
    Ok(db)
}

fn upgrade_snapshot(path: &Path) -> Result<usize> {
    let original = {
        let db = open_source(path)?;
        validate_rehearsal_schema(&db)
            .context("Unsupported SQLite snapshot or migration history")?
    };
    let migrations = embedded_migrations();
    if original != migrations.len() {
        let runtime = runtime_from_env(
            AxEnv::new()
                .with_secret("db_dialect", "sqlite")
                .with_secret(
                    "db_url",
                    format!(
                        "sqlite:{}",
                        path.to_str().context("Snapshot path is not UTF-8")?
                    ),
                ),
        )?;
        let applied = AxMigrationExecutor::apply_migrations(&runtime, &migrations)?;
        ensure!(
            applied.len() == migrations.len() - original,
            "Unexpected SQLite snapshot upgrade history"
        );
    }
    Ok(migrations.len() - original)
}

fn copy_table(
    source: &Connection,
    tx: &mut Transaction<'_>,
    table: &str,
    columns: &str,
) -> Result<u64> {
    let mut query = source.prepare(&format!("SELECT {columns} FROM {table}"))?;
    let placeholders = (1..=query.column_count())
        .map(|position| format!("${position}"))
        .collect::<Vec<_>>()
        .join(",");
    let insert = tx.prepare(&format!(
        "INSERT INTO legura.{table} ({columns}) VALUES ({placeholders})"
    ))?;
    let mut rows = query.query([])?;
    let mut copied = 0;
    while let Some(row) = rows.next()? {
        let mut fields: Vec<Box<dyn ToSql + Sync>> = Vec::with_capacity(insert.params().len());
        for (index, kind) in insert.params().iter().enumerate() {
            match *kind {
                Type::TEXT => fields.push(Box::new(row.get::<_, Option<String>>(index)?)),
                Type::INT4 => fields.push(Box::new(row.get::<_, Option<i32>>(index)?)),
                _ => anyhow::bail!("Unexpected PostgreSQL column type for {table}"),
            }
        }
        let values: Vec<&(dyn ToSql + Sync)> = fields.iter().map(|value| value.as_ref()).collect();
        let changed = tx.execute(&insert, &values).map_err(|error| {
            let code = error.code().map_or("unknown", |code| code.code());
            anyhow::anyhow!(
                "PostgreSQL rejected a row in {table} ({code}); source values were not printed"
            )
        })?;
        ensure!(changed == 1, "Unexpected row count for {table}");
        copied += 1;
    }
    let count: i64 = tx
        .query_one(&format!("SELECT count(*) FROM legura.{table}"), &[])?
        .try_get(0)?;
    ensure!(
        u64::try_from(count)? == copied,
        "Row count mismatch for {table}"
    );
    Ok(copied)
}

fn validate_table_inventory(source: &Connection) -> Result<()> {
    let expected: BTreeSet<_> = TABLES.iter().map(|(name, _)| (*name).to_owned()).collect();
    let mut query = source.prepare(
        "SELECT name FROM sqlite_schema WHERE type='table' AND name LIKE 'legura!_%' ESCAPE '!' AND name <> 'legura_media_cleanup'",
    )?;
    let actual = query
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<BTreeSet<_>>>()?;
    ensure!(
        expected == actual,
        "SQLite product table inventory differs from the importer"
    );
    Ok(())
}

fn copy_media(source: &Connection, store: &StoreId, input: &Path, output: &Path) -> Result<u64> {
    ensure!(
        std::fs::symlink_metadata(input)?.file_type().is_dir(),
        "Expected a regular source media directory"
    );
    let from = LocalStorage::open(input, store.clone(), MAX_OBJECT_BYTES)?;
    let audit = crate::media_audit::audit(source, &from, store)?;
    ensure!(
        audit.objects <= MAX_OBJECTS && audit.bytes <= MAX_MEDIA_BYTES,
        "Media inventory exceeds the migration limit"
    );
    new_dir(output)?;
    let to = LocalStorage::open(output, store.clone(), MAX_OBJECT_BYTES)?;
    let mut statement =
        source.prepare("SELECT id,byte_size,sha256 FROM legura_media ORDER BY id")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let size: u64 = row.get(1)?;
        let hash: String = row.get(2)?;
        let reference = ObjectRef {
            store: store.clone(),
            key: ObjectKey::parse(&id)?,
        };
        let bytes = from.get(&reference)?;
        ensure!(
            bytes.len() as u64 == size && format!("{:x}", Sha256::digest(&bytes)) == hash,
            "Media changed during the copy"
        );
        let mut file = create_file(&output.join(reference.key.as_str()))?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }
    ensure!(
        crate::media_audit::audit(source, &to, store)? == audit,
        "Copied media inventory differs from SQLite"
    );
    Ok(audit.objects)
}

pub fn migrate(
    env: &AxEnv,
    sqlite: &Path,
    store_id: &str,
    input_media: &Path,
    database: &str,
    output_media: &Path,
) -> Result<MigrationReport> {
    ensure!(
        valid_database_name(database),
        "Expected a new lowercase PostgreSQL database name"
    );
    let store = StoreId::parse(store_id)?;
    let maintenance = config(env)?;
    let database_config = env.database_config()?;
    let mut url = url::Url::parse(
        database_config
            .url
            .as_deref()
            .context("Missing PostgreSQL URL")?,
    )
    .map_err(|_| anyhow::anyhow!("Expected a PostgreSQL URL"))?;
    ensure!(
        matches!(url.scheme(), "postgres" | "postgresql"),
        "Expected a PostgreSQL URL"
    );
    url.set_path(database);
    let mut admin = maintenance.connect(NoTls)?;
    ensure!(
        admin
            .query_opt("SELECT 1 FROM pg_database WHERE datname=$1", &[&database])?
            .is_none(),
        "Migration database must be new"
    );
    with_sqlite_snapshot(sqlite, |snapshot| {
        let upgraded = upgrade_snapshot(snapshot)?;
        let source = open_source(snapshot)?;
        validate_current(&source)?;
        validate(&source)?;
        validate_table_inventory(&source)?;
        ensure!(
            !source.prepare("PRAGMA foreign_key_check")?.exists([])?,
            "SQLite snapshot has foreign key violations"
        );
        let installed: i64 =
            source.query_row("SELECT count(*) FROM legura_installation", [], |row| {
                row.get(0)
            })?;
        ensure!(installed == 1, "Expected one existing Legura installation");
        let pending: bool = source.query_row(
            "SELECT EXISTS(SELECT 1 FROM legura_media_cleanup)",
            [],
            |row| row.get(0),
        )?;
        ensure!(
            !pending,
            "Resolve pending SQLite media cleanup before migrating"
        );
        let media_objects = copy_media(&source, &store, input_media, output_media)?;

        // The new database is reserved by PostgreSQL and is not activated by this command.
        admin.batch_execute(&format!(
            "CREATE DATABASE \"{database}\" TEMPLATE template0"
        ))?;
        admin.batch_execute(&format!(
            "ALTER DATABASE \"{database}\" SET search_path=legura"
        ))?;
        let mut target = maintenance.clone();
        target.dbname(database);
        let mut target = target.connect(NoTls)?;
        target.batch_execute("CREATE SCHEMA legura")?;
        ensure!(
            target
                .query_one("SELECT current_schema()='legura'", &[])?
                .try_get::<_, bool>(0)?,
            "PostgreSQL role must use the legura schema"
        );
        {
            let runtime = runtime_from_env(
                AxEnv::new()
                    .with_secret("db_dialect", "postgres")
                    .with_secret("db_transport", "direct")
                    .with_secret("db_url", url.as_str()),
            )?;
            AxMigrationExecutor::apply_migration(
                &runtime,
                &AxMigration {
                    version: "20261214000000_001".into(),
                    name: "baseline".into(),
                    checksum: migration_hash(UP, DOWN),
                    up_sql: UP.into(),
                    down_sql: DOWN.into(),
                },
            )?;
        }
        let mut tx = target.transaction()?;
        // Only the import skips starter seeding and timestamp generation. FK and CHECK constraints stay enabled.
        tx.batch_execute(
            "ALTER TABLE legura.legura_installation DISABLE TRIGGER legura_seed_site;
            ALTER TABLE legura.legura_posts DISABLE TRIGGER legura_posts_record_creation;
            DELETE FROM legura.legura_general_settings; DELETE FROM legura.legura_languages;
            DELETE FROM legura.legura_public_theme; DELETE FROM legura.legura_menu_locations;",
        )?;
        let mut rows = 0;
        for &(table, columns) in TABLES {
            rows += copy_table(&source, &mut tx, table, columns)
                .with_context(|| format!("Failed to import {table}"))?;
        }
        tx.batch_execute(
            "ALTER TABLE legura.legura_installation ENABLE TRIGGER legura_seed_site;
            ALTER TABLE legura.legura_posts ENABLE TRIGGER legura_posts_record_creation;",
        )?;
        tx.commit()?;
        Ok(MigrationReport {
            sqlite_migrations_on_copy: upgraded,
            tables: TABLES.len(),
            rows,
            media_objects,
        })
    })
}
