//! Offline database and media recovery for a trusted local Legura installation.
use crate::storage::{
    LocalStorage, ObjectKey, ObjectRef, ObjectStorage, StoreId, MAX_OBJECT_BYTES,
};
use anyhow::{ensure, Context, Result};
use axonyx_runtime::backend::AxEnv;
use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, OpenOptions};
use postgres::{config::Host, Config, GenericClient, IsolationLevel, NoTls};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    env, fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
    process::{Command, Stdio},
};

const DUMP: &str = "database.dump";
const MANIFEST: &str = "manifest.json";
const MEDIA: &str = "media";
const MAX_DUMP_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_BUNDLE_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;
const MAX_OBJECTS: usize = 10_000;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileRecord {
    size: u64,
    sha256: String,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MediaRecord {
    id: String,
    file: FileRecord,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u32,
    store: String,
    dump: FileRecord,
    objects: Vec<MediaRecord>,
}

pub(crate) fn config(env: &AxEnv) -> Result<Config> {
    let config = crate::postgres_local::local_config(env)?
        .context("Set a direct loopback PostgreSQL connection with sslmode=disable")?;
    ensure!(
        config.get_user().is_some() && config.get_dbname().is_some_and(valid_database_name),
        "Specify a user and a simple lowercase database name in the connection URL"
    );
    // Both the Rust client and the PostgreSQL tools must target the same address.
    ensure!(config.get_hostaddrs().is_empty() && config.get_options().is_none(), "Use an explicit loopback host and configure the schema on the database role, not in URL options");
    Ok(config)
}

fn tool(bin: &Path, name: &str, config: &Config) -> Result<Command> {
    let path = bin
        .canonicalize()?
        .join(format!("{name}{}", env::consts::EXE_SUFFIX));
    ensure!(
        fs::metadata(&path)?.is_file(),
        "Missing PostgreSQL tool: {name}"
    );
    let [Host::Tcp(host)] = config.get_hosts() else {
        anyhow::bail!("Expected one loopback PostgreSQL host");
    };
    let mut command = Command::new(path);
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().to_ascii_uppercase().starts_with("PG") {
            command.env_remove(key);
        }
    }
    command
        .env("PGHOST", host)
        .env(
            "PGPORT",
            config
                .get_ports()
                .first()
                .copied()
                .unwrap_or(5432)
                .to_string(),
        )
        .env(
            "PGUSER",
            config.get_user().context("PostgreSQL user is missing")?,
        )
        .env(
            "PGDATABASE",
            config
                .get_dbname()
                .context("PostgreSQL database is missing")?,
        )
        .env("PGCONNECT_TIMEOUT", "5")
        .env("PGSSLMODE", "disable")
        .arg("--no-password");
    if let Some(password) = config.get_password() {
        command.env(
            "PGPASSWORD",
            std::str::from_utf8(password)
                .map_err(|_| anyhow::anyhow!("PostgreSQL password must be UTF-8"))?,
        );
    }
    Ok(command)
}

pub(crate) fn new_dir(path: &Path) -> Result<()> {
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    builder
        .create(path)
        .context("Destination directory must be new")?;
    Ok(())
}

pub(crate) fn create_file(path: &Path) -> Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}

fn directory(path: &Path) -> Result<Dir> {
    ensure!(
        fs::symlink_metadata(path)?.file_type().is_dir(),
        "Expected a regular directory"
    );
    Ok(Dir::open_ambient_dir(path, cap_std::ambient_authority())?)
}

fn open_file(dir: &Dir, name: &str, limit: u64) -> Result<fs::File> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    ensure!(
        dir.symlink_metadata(name)?.file_type().is_file(),
        "Expected a regular bundle file"
    );
    let file = dir.open_with(name, &options)?;
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_file() && (1..=limit).contains(&metadata.len()),
        "Bundle file size is invalid"
    );
    Ok(file.into_std())
}

fn hash_file(file: &mut fs::File, limit: u64) -> Result<FileRecord> {
    let mut hash = Sha256::new();
    let size = io::copy(&mut (&mut *file).take(limit + 1), &mut hash)?;
    ensure!((1..=limit).contains(&size), "Bundle file size is invalid");
    file.seek(SeekFrom::Start(0))?;
    Ok(FileRecord {
        size,
        sha256: format!("{:x}", hash.finalize()),
    })
}

fn select_media(db: &mut impl GenericClient, store: &StoreId) -> Result<Vec<MediaRecord>> {
    let pending: bool = db
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM legura.legura_media_cleanup)",
            &[],
        )?
        .get(0);
    ensure!(
        !pending,
        "Resolve pending media cleanup before backup or restore"
    );
    let rows = db.query("SELECT id,store_id,byte_size,sha256 FROM legura.legura_media ORDER BY id COLLATE \"C\" LIMIT 10001", &[])?;
    ensure!(
        rows.len() <= MAX_OBJECTS,
        "Media inventory exceeds the bundle limit"
    );
    rows.into_iter()
        .map(|row| {
            let id: String = row.try_get(0)?;
            let stored: String = row.try_get(1)?;
            let size = u64::try_from(row.try_get::<_, i32>(2)?)?;
            let sha256: String = row.try_get(3)?;
            ensure!(
                stored == store.as_str() && (1..=MAX_OBJECT_BYTES).contains(&size),
                "Media metadata does not match the configured store"
            );
            ObjectKey::parse(&id)?;
            ObjectKey::parse(&sha256)?;
            Ok(MediaRecord {
                id,
                file: FileRecord { size, sha256 },
            })
        })
        .collect()
}

fn checked_media(storage: &LocalStorage, store: &StoreId, object: &MediaRecord) -> Result<Vec<u8>> {
    let bytes = storage.get(&ObjectRef {
        store: store.clone(),
        key: ObjectKey::parse(&object.id)?,
    })?;
    ensure!(
        bytes.len() as u64 == object.file.size
            && format!("{:x}", Sha256::digest(&bytes)) == object.file.sha256,
        "Media object {} does not match its size or checksum",
        object.id
    );
    Ok(bytes)
}

fn validate_inventory(manifest: &Manifest) -> Result<()> {
    ensure!(
        manifest.format == 1 && manifest.objects.len() <= MAX_OBJECTS,
        "Unsupported PostgreSQL bundle manifest"
    );
    ObjectKey::parse(&manifest.dump.sha256)?;
    ensure!(
        (1..=MAX_DUMP_BYTES).contains(&manifest.dump.size),
        "Database dump size is invalid"
    );
    let mut size = manifest.dump.size;
    let mut previous = "";
    for object in &manifest.objects {
        ObjectKey::parse(&object.id)?;
        ObjectKey::parse(&object.file.sha256)?;
        ensure!(
            object.id.as_str() > previous && (1..=MAX_OBJECT_BYTES).contains(&object.file.size),
            "Invalid or duplicate media inventory item"
        );
        previous = &object.id;
        size += object.file.size;
        ensure!(
            size <= MAX_BUNDLE_BYTES,
            "PostgreSQL bundle exceeds the size limit"
        );
    }
    Ok(())
}

pub fn backup(
    env: &AxEnv,
    bin: &Path,
    store_id: &str,
    media_root: &Path,
    destination: &Path,
) -> Result<usize> {
    let config = config(env)?;
    let store = StoreId::parse(store_id)?;
    directory(media_root)?;
    let media = LocalStorage::open(media_root, store.clone(), MAX_OBJECT_BYTES)?;
    let mut command = tool(bin, "pg_dump", &config)?;
    let mut client = config
        .connect(NoTls)
        .context("Cannot connect to the local source database")?;
    let mut tx = client
        .build_transaction()
        .isolation_level(IsolationLevel::RepeatableRead)
        .read_only(true)
        .start()?;
    let snapshot: String = tx
        .query_one("SELECT pg_export_snapshot()", &[])?
        .try_get(0)?;
    let objects = select_media(&mut tx, &store)?;
    new_dir(destination)?;
    new_dir(&destination.join(MEDIA))?;
    let mut dump = create_file(&destination.join(DUMP))?;
    let mut child = command
        .args([
            "--format=custom",
            "--schema=legura",
            "--exclude-table-data=legura.ax_sessions",
            "--lock-wait-timeout=5s",
            "--no-owner",
            "--no-privileges",
            "--snapshot",
            &snapshot,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut stdout = child
        .stdout
        .take()
        .expect("pg_dump stdout is piped")
        .take(MAX_DUMP_BYTES + 1);
    let copied = io::copy(&mut stdout, &mut dump);
    if !matches!(copied, Ok(size) if size <= MAX_DUMP_BYTES) {
        let _ = child.kill();
    }
    drop(stdout);
    let status = child.wait()?;
    ensure!(
        copied? <= MAX_DUMP_BYTES,
        "Database dump exceeds the bundle limit"
    );
    ensure!(
        status.success(),
        "pg_dump failed; no verified bundle was produced"
    );
    dump.sync_all()?;
    drop(dump);
    let mut dump = open_file(&directory(destination)?, DUMP, MAX_DUMP_BYTES)?;
    let manifest = Manifest {
        format: 1,
        store: store.as_str().into(),
        dump: hash_file(&mut dump, MAX_DUMP_BYTES)?,
        objects,
    };
    validate_inventory(&manifest)?;
    for object in &manifest.objects {
        let bytes = checked_media(&media, &store, object)?;
        let mut file = create_file(&destination.join(MEDIA).join(&object.id))?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }
    tx.commit()?;
    let encoded = serde_json::to_vec_pretty(&manifest)?;
    ensure!(
        encoded.len() as u64 <= MAX_MANIFEST_BYTES,
        "Manifest exceeds the size limit"
    );
    let mut receipt = create_file(&destination.join(MANIFEST))?;
    receipt.write_all(&encoded)?;
    receipt.sync_all()?;
    verify(destination)
}

fn names(path: &Path) -> Result<BTreeSet<String>> {
    fs::read_dir(path)?
        .map(|entry| {
            entry?
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Unexpected non-UTF-8 file name"))
        })
        .collect()
}

fn validate_bundle(bundle: &Path) -> Result<(Manifest, StoreId, LocalStorage, fs::File)> {
    let root = directory(bundle)?;
    ensure!(
        names(bundle)? == [DUMP, MANIFEST, MEDIA].map(String::from).into(),
        "Unexpected PostgreSQL bundle layout"
    );
    let mut bytes = Vec::new();
    open_file(&root, MANIFEST, MAX_MANIFEST_BYTES)?
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_MANIFEST_BYTES,
        "Manifest exceeds the size limit"
    );
    let manifest: Manifest = serde_json::from_slice(&bytes)?;
    validate_inventory(&manifest)?;
    let store = StoreId::parse(&manifest.store)?;
    let mut dump = open_file(&root, DUMP, MAX_DUMP_BYTES)?;
    ensure!(
        hash_file(&mut dump, MAX_DUMP_BYTES)? == manifest.dump,
        "Database dump checksum mismatch"
    );
    let media_root = bundle.join(MEDIA);
    directory(&media_root)?;
    ensure!(
        names(&media_root)?
            == manifest
                .objects
                .iter()
                .map(|object| object.id.clone())
                .collect(),
        "Bundle media inventory mismatch"
    );
    let media = LocalStorage::open(&media_root, store.clone(), MAX_OBJECT_BYTES)?;
    for object in &manifest.objects {
        checked_media(&media, &store, object)?;
    }
    Ok((manifest, store, media, dump))
}

pub fn verify(bundle: &Path) -> Result<usize> {
    Ok(validate_bundle(bundle)?.0.objects.len())
}

pub(crate) fn valid_database_name(name: &str) -> bool {
    (1..=63).contains(&name.len())
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub fn restore(
    env: &AxEnv,
    bin: &Path,
    bundle: &Path,
    database: &str,
    media_root: &Path,
) -> Result<usize> {
    ensure!(valid_database_name(database), "New database name must start with a lowercase letter and contain only lowercase ASCII letters, digits or underscores");
    let config = config(env)?;
    let mut admin = config
        .connect(NoTls)
        .context("Cannot connect to the local maintenance database")?;
    ensure!(
        admin
            .query_opt("SELECT 1 FROM pg_database WHERE datname=$1", &[&database])?
            .is_none(),
        "Restore database must be new"
    );
    let (manifest, store, media, dump) = validate_bundle(bundle)?;
    let mut target = config.clone();
    target.dbname(database);
    let mut command = tool(bin, "pg_restore", &target)?;
    new_dir(media_root)?;
    for object in &manifest.objects {
        let bytes = checked_media(&media, &store, object)?;
        let mut file = create_file(&media_root.join(&object.id))?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }
    // The identifier is validated above; CREATE DATABASE is the no-clobber boundary.
    admin.batch_execute(&format!(
        "CREATE DATABASE \"{database}\" TEMPLATE template0"
    ))?;
    let mut client = target.connect(NoTls)?;
    // A schema-filtered pg_restore restores its objects, not the namespace itself.
    client.batch_execute("CREATE SCHEMA legura")?;
    let status = command
        .args([
            "--dbname",
            database,
            "--single-transaction",
            "--exit-on-error",
            "--no-owner",
            "--no-privileges",
            "--no-tablespaces",
            "--schema=legura",
        ])
        .stdin(dump)
        .stdout(Stdio::null())
        .status()?;
    ensure!(
        status.success(),
        "Restore failed; the new database and directory remain inactive"
    );
    ensure!(
        select_media(&mut client, &store)? == manifest.objects,
        "Restored catalog does not match the bundle"
    );
    let sessions: i64 = client
        .query_one("SELECT count(*) FROM legura.ax_sessions", &[])?
        .try_get(0)?;
    ensure!(
        sessions == 0,
        "Recovered database unexpectedly contains sessions; do not activate it"
    );
    admin.batch_execute(&format!(
        "ALTER DATABASE \"{database}\" SET search_path=legura"
    ))?;
    let restored = LocalStorage::open(media_root, store.clone(), MAX_OBJECT_BYTES)?;
    for object in &manifest.objects {
        checked_media(&restored, &store, object)?;
    }
    Ok(manifest.objects.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(url: &str) -> AxEnv {
        AxEnv::new()
            .with_secret("db_dialect", "postgres")
            .with_secret("db_transport", "direct")
            .with_secret("db_url", url)
    }

    #[test]
    fn recovery_configuration_rejects_non_loopback_and_ambiguous_database_names() {
        assert!(config(&env("postgresql://owner@127.0.0.1/legura?sslmode=disable")).is_ok());
        for url in [
            "postgresql://owner@192.0.2.1/legura?sslmode=disable",
            "postgresql://owner@127.0.0.1/bad%20name?sslmode=disable",
            "postgresql://owner@127.0.0.1/legura?sslmode=disable&hostaddr=192.0.2.1",
        ] {
            assert!(config(&env(url)).is_err());
        }
    }
}
