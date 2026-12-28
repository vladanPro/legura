use anyhow::{bail, ensure, Context, Result};
use axonyx_runtime::backend::{runtime_from_env, AxEnv, AxMigration, AxMigrationExecutor};
use axonyx_runtime::password::{AxPassword, MAX_PASSWORD_BYTES};
use axonyx_runtime::server::AxUnavailableFileStorage;
use legura::database_contract::{
    embedded_migrations, validate, validate_current, validate_structure,
};
#[cfg(test)]
use legura::database_contract::{migration_hash, MIGRATIONS};
use rusqlite::{
    backup::{Backup, StepResult},
    Connection, OpenFlags, TransactionBehavior,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, IsTerminal, Read, Write},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u32,
    product: String,
    version: String,
    database_sha256: String,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Legura maintenance failed: {error:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [command, root] if command == "config-local" => {
            configure_local(Path::new(root))?;
            println!("New local HTTP configuration created. Read the setup token from the private .env file; secrets were not printed.");
        }
        [command, package, data] if command == "config-https" => {
            configure_https(Path::new(package), Path::new(data))?;
            println!("NEW HTTPS-mode configuration created with private external data paths and independent secrets. No TLS, proxy, service or existing installation was changed; read the setup token from the private .env file.");
        }
        [command, archive, recovery, package, mode] if command == "config-recovery" => {
            let mode = match mode.to_str() {
                Some("https") => legura::recovery_config::CookieMode::Https,
                Some("local-http") => legura::recovery_config::CookieMode::LocalHttp,
                _ => bail!("Choose https or local-http explicitly; no configuration was created"),
            };
            legura::recovery_config::generate(Path::new(archive), Path::new(recovery), Path::new(package), mode)?;
            println!("NEW private recovery .env created with independent secrets; secret values were not printed. No service or existing configuration was changed. Clear conflicting process overrides before startup; cookie mode does not configure TLS or network binding.");
        }
        [command, destination] if command == "init" => {
            initialize(Path::new(destination))?;
            println!("Empty database initialized with compatible migrations. Configure independent secrets before starting browser setup.");
        }
        [command, source, destination] if command == "backup" => {
            backup(Path::new(source), Path::new(destination))?;
            println!("Backup verified. Protect this directory: it contains private content and password hashes.");
        }
        [command, database, confirmation] if command == "reset-password" && confirmation == "--offline" => {
            let stdin = io::stdin();
            ensure!(!stdin.is_terminal(), "Pipe one password to standard input; do not pass it as an argument");
            let mut password = String::new();
            stdin.lock().take((MAX_PASSWORD_BYTES + 3) as u64).read_to_string(&mut password)?;
            let password = password.strip_suffix('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).unwrap_or(&password);
            reset_password(Path::new(database), password)?;
            println!("Administrator password reset and existing sessions revoked. You can now restart Legura.");
        }
        [command, bundle] if command == "verify" => {
            verify(Path::new(bundle))?;
            println!("Backup integrity and migration compatibility verified.");
        }
        [command, package] if command == "verify-package" => {
            legura::package_verify::verify(Path::new(package))?;
            println!("Native package file inventory and checksums verified. This is not an authenticity signature or installation safety check.");
        }
        [command, source] if command == "content-check" => {
            let report = content_check(Path::new(source))?;
            println!("{}", serde_json::to_string(&report)?);
            ensure!(report.invalid == 0, "Stored content is incompatible; no rows were repaired or changed");
        }
        [command, database, store, root] if command == "media-check" => {
            let store = legura::storage::StoreId::parse(store.to_str().context("store ID must be UTF-8")?)?;
            let storage = legura::storage::LocalStorage::open(Path::new(root), store.clone(), legura::storage::MAX_OBJECT_BYTES)?;
            let report = legura::media_audit::audit(&open_readonly(Path::new(database))?, &storage, &store)?;
            println!("{}", serde_json::to_string(&report)?);
        }
        [command, archive] if command == "archive-verify" => {
            println!("{}", serde_json::to_string(&legura::backup_archive::verify(Path::new(archive))?)?);
        }
        [command, archive, destination] if command == "archive-restore" => {
            let report = legura::backup_archive::restore(Path::new(archive), Path::new(destination))?;
            println!("{}", serde_json::to_string(&report)?);
            eprintln!("Recovered to a NEW inactive directory. Full CMS migration compatibility is NOT checked. Do not switch configuration or start this database before that check; use independent session secrets.");
        }
        [command, archive, destination] if command == "archive-check-recovery" => {
            let report = legura::backup_archive::check_recovery(Path::new(archive), Path::new(destination))?;
            println!("{}", serde_json::to_string(&report)?);
            eprintln!("Current SQLite schema, migrations, content and media checked. Recovery is still inactive; no configuration or secrets were changed.");
        }
        [command, package, archive, recovery] if command == "upgrade-preflight" => {
            legura::package_verify::verify(Path::new(package))
                .context("Candidate package verification failed")?;
            let report = legura::backup_archive::check_recovery(Path::new(archive), Path::new(recovery))
                .context("Inactive recovery verification failed")?;
            println!("{}", serde_json::to_string(&report)?);
            eprintln!("Read-only preflight passed for the candidate package and inactive recovery. No configuration or service was changed. This does not verify writer shutdown, run migrations or authorize rollback.");
        }
        [command, archive, workspace] if command == "upgrade-rehearse" => {
            let report = legura::backup_archive::rehearse_upgrade(Path::new(archive), Path::new(workspace))?;
            println!("{}", serde_json::to_string(&report)?);
            eprintln!("Upgrade rehearsal verified a new archive. All copies remain inactive; no configuration or service was changed.");
        }
        [command, snapshot, store, root, archive] if command == "archive-pack-snapshot" => {
            let store = legura::storage::StoreId::parse(store.to_str().context("store ID must be UTF-8")?)?;
            let storage = legura::storage::LocalStorage::open(Path::new(root), store.clone(), legura::storage::MAX_OBJECT_BYTES)?;
            println!("{}", serde_json::to_string(&legura::backup_archive::pack_snapshot(Path::new(snapshot), &storage, &store, Path::new(archive))?)?);
        }
        [command, database, store, root, archive] if command == "archive-backup" => {
            let store = legura::storage::StoreId::parse(store.to_str().context("store ID must be UTF-8")?)?;
            let storage = legura::storage::LocalStorage::open(Path::new(root), store.clone(), legura::storage::MAX_OBJECT_BYTES)?;
            println!("{}", serde_json::to_string(&legura::backup_archive::backup(Path::new(database), &storage, &store, Path::new(archive))?)?);
        }
        [command, bundle, destination] if command == "restore" => {
            restore(Path::new(bundle), Path::new(destination))?;
            println!("Restored to a NEW database. Stop the CMS before switching its database configuration; rotate the session key.");
        }
        [command, bin, store, media, bundle, confirmation] if command == "postgres-backup" && confirmation == "--offline" => {
            let count = legura::postgres_recovery::backup(&AxEnv::from_env(), Path::new(bin), store.to_str().context("Store ID must be UTF-8")?, Path::new(media), Path::new(bundle))?;
            println!("PostgreSQL backup verified with {count} media objects. Protect this directory; it contains private content and credentials.");
        }
        [command, bundle] if command == "postgres-verify" => {
            let count = legura::postgres_recovery::verify(Path::new(bundle))?;
            println!("PostgreSQL bundle integrity verified ({count} media objects). This is not an authenticity or restore check.");
        }
        [command, bin, bundle, database, media, confirmation] if command == "postgres-restore" && confirmation == "--offline" => {
            let count = legura::postgres_recovery::restore(&AxEnv::from_env(), Path::new(bin), Path::new(bundle), database.to_str().context("Database name must be UTF-8")?, Path::new(media))?;
            println!("Restored a NEW inactive PostgreSQL database and media directory ({count} objects). Use independent session secrets before startup.");
        }
        [command, source, store, input_media, database, output_media, confirmation] if command == "sqlite-to-postgres" && confirmation == "--offline" => {
            let report = legura::sqlite_to_postgres::migrate(&AxEnv::from_env(), Path::new(source), store.to_str().context("Store ID must be UTF-8")?, Path::new(input_media), database.to_str().context("Database name must be UTF-8")?, Path::new(output_media))?;
            println!("{}", serde_json::to_string(&report)?);
            eprintln!("Migrated to a NEW inactive PostgreSQL database and media directory; the SQLite source and configuration were not changed. Use fresh session secrets before startup.");
        }
        _ => bail!(concat!(
            "usage: legura-maintenance config-local <package-directory> | config-https <package-directory> <private-data-directory> | init <new-database-file>",
            " | backup <database-file> <new-backup-directory> | verify <backup-directory>",
            " | reset-password <database-file> --offline (password via stdin; stop Legura first)",
            " | verify-package <fresh-package-directory>",
            " | restore <backup-directory> <new-database-file> | content-check <database-file>",
            " | media-check <database-file> <store-id> <private-media-directory>",
            " | archive-pack-snapshot <frozen-snapshot-file> <store-id> <private-media-directory> <new-archive>",
            " | archive-backup <database-file> <store-id> <private-media-directory> <new-archive>",
            " | archive-verify <archive> | archive-restore <archive> <new-private-directory>",
            " | archive-check-recovery <archive> <inactive-recovery-directory>",
            " | upgrade-preflight <fresh-candidate-directory> <archive> <inactive-recovery-directory>",
            " | upgrade-rehearse <archive> <new-private-workspace>",
            " | config-recovery <archive> <inactive-recovery-directory> <package-directory> <https|local-http>",
            " | postgres-backup <pg-bin> <store-id> <private-media-directory> <new-bundle-directory> --offline",
            " | postgres-verify <bundle-directory>",
            " | postgres-restore <pg-bin> <bundle-directory> <new-database-name> <new-media-directory> --offline",
            " | sqlite-to-postgres <sqlite-file> <store-id> <source-media-directory> <new-database-name> <new-media-directory> --offline"
        )),
    }
    Ok(())
}

fn reset_password(path: &Path, password: &str) -> Result<()> {
    ensure!(
        (10..=256).contains(&password.chars().count())
            && password.len() <= MAX_PASSWORD_BYTES
            && !password.contains(['\r', '\n', '\0']),
        "Use one password of 10 to 256 characters without line breaks or NUL"
    );
    regular_file(path)?;
    let mut connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    connection.busy_timeout(Duration::from_secs(5))?;
    connection.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA foreign_keys = ON;")?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    validate_current(&tx)?;
    let owner: String = tx
        .query_row(
            "SELECT u.id FROM legura_installation i JOIN legura_users u ON u.id = i.admin_id \
         JOIN legura_credentials c ON c.user_id = u.id AND c.email = u.email \
         WHERE i.id = 1 AND u.role = 'admin'",
            [],
            |row| row.get(0),
        )
        .context("No installed administrator with matching credentials")?;
    let hash = AxPassword::hash(password)?;
    ensure!(
        tx.execute(
            "UPDATE legura_credentials SET password_hash = ?1 WHERE user_id = ?2",
            [&hash, &owner]
        )? == 1,
        "Administrator credential was not updated"
    );
    let has_sessions: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name = 'ax_sessions' AND type = 'table')",
        [],
        |row| row.get(0),
    )?;
    if has_sessions {
        tx.execute("DELETE FROM ax_sessions WHERE subject = ?", [&owner])?;
    }
    tx.commit()?;
    Ok(())
}

fn content_check(path: &Path) -> Result<legura::content_audit::ContentAudit> {
    let connection = open_readonly(path)?;
    validate_structure(&connection)?;
    legura::content_audit::audit(&connection)
        .context("Cannot audit content storage; verify compatible content migrations first")
}

fn random_secret() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|_| anyhow::anyhow!("OS randomness unavailable"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn configure_local(root: &Path) -> Result<()> {
    ensure!(
        fs::symlink_metadata(root)?.file_type().is_dir(),
        "package root must be a directory, not a symlink"
    );
    let data = root.join("data");
    ensure!(
        fs::symlink_metadata(&data)?.file_type().is_dir(),
        "data must be a directory, not a symlink"
    );
    let database = data.join("legura.db");
    validate(&open_readonly(&database)?)?;
    let session = random_secret()?;
    let setup = random_secret()?;
    ensure!(
        session != setup,
        "independent secrets could not be generated"
    );
    let content = format!("AX_SECRET_DB_URL=sqlite://data/legura.db\nAX_SECRET_DB_DIALECT=sqlite\nAX_SECRET_SESSION_KEY={session}\nAX_SECRET_SETUP_TOKEN={setup}\nAX_SECRET_SESSION_COOKIE_SECURE=false\n");
    let path = root.join(".env");
    // create_new refuses existing configuration, including symlinks and empty files.
    let mut file = private_file(&path)?;
    let result = file
        .write_all(content.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(&path);
    }
    result.context("could not persist local configuration")
}

fn configure_https(package: &Path, data: &Path) -> Result<()> {
    ensure!(
        fs::symlink_metadata(package)?.file_type().is_dir(),
        "package root must be a directory, not a symlink"
    );
    ensure!(
        fs::symlink_metadata(data)?.file_type().is_dir(),
        "private data root must be a directory, not a symlink"
    );
    let package = package.canonicalize()?;
    let data = data.canonicalize()?;
    ensure!(
        !data.starts_with(&package) && !package.starts_with(&data),
        "private data must be separate from replaceable program files"
    );
    ensure!(
        !package
            .components()
            .any(|part| part.as_os_str().to_str().is_some_and(|name| name
                .eq_ignore_ascii_case("public")
                || name.eq_ignore_ascii_case("dist"))),
        "private configuration cannot be created inside public assets"
    );
    let database = data.join("legura.db");
    let media = data.join("media");
    regular_file(&database)?;
    ensure!(
        fs::symlink_metadata(&media)?.file_type().is_dir(),
        "private media root must be an existing directory, not a symlink"
    );
    ensure!(
        fs::read_dir(&media)?.next().is_none(),
        "fresh private media root must be empty"
    );
    let connection = open_readonly(&database)?;
    validate_current(&connection)?;
    for table in [
        "legura_users",
        "legura_credentials",
        "legura_installation",
        "legura_posts",
        "legura_media",
        "legura_post_images",
        "legura_media_cleanup",
    ] {
        let count: i64 =
            connection.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })?;
        ensure!(
            count == 0,
            "config-https only accepts an empty new installation"
        );
    }
    let database_path = dotenv_path(&database)?;
    let media_path = dotenv_path(&media)?;
    let url = format!("sqlite:{database_path}");
    let session = random_secret()?;
    let setup = random_secret()?;
    let store = format!("store-{}", &random_secret()?[..16]);
    ensure!(
        session != setup,
        "independent secrets could not be generated"
    );
    let env = AxEnv::new()
        .with_secret("db_url", &url)
        .with_secret("db_dialect", "sqlite")
        .with_secret("media_driver", "local")
        .with_secret("media_root", media_path)
        .with_secret("media_store_id", &store);
    let _storage =
        legura::media_config::configure(&env, &package, Arc::new(AxUnavailableFileStorage))
            .map_err(|_| anyhow::anyhow!("private data/media configuration is not supported"))?;
    let content = format!("AX_SECRET_DB_URL={url}\nAX_SECRET_DB_DIALECT=sqlite\nAX_SECRET_SESSION_KEY={session}\nAX_SECRET_SETUP_TOKEN={setup}\nAX_SECRET_SESSION_COOKIE_SECURE=true\nAX_SECRET_MEDIA_DRIVER=local\nAX_SECRET_MEDIA_ROOT={media_path}\nAX_SECRET_MEDIA_STORE_ID={store}\n");
    let path = package.join(".env");
    let mut file = private_file(&path)?;
    let result = file
        .write_all(content.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(&path);
    }
    result.context("could not persist HTTPS-mode configuration")
}

fn dotenv_path(path: &Path) -> Result<&str> {
    let value = path.to_str().context("configuration paths must be UTF-8")?;
    ensure!(
        value.trim() == value
            && !value
                .chars()
                .any(|c| c.is_control() || c == '\'' || c == '"'),
        "configuration path cannot be represented safely in dotenv"
    );
    Ok(value)
}

fn regular_file(path: &Path) -> Result<()> {
    ensure!(
        fs::symlink_metadata(path)?.file_type().is_file(),
        "expected a regular file, not a symlink"
    );
    Ok(())
}

fn open_readonly(path: &Path) -> Result<Connection> {
    regular_file(path)?;
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    connection.busy_timeout(Duration::from_secs(5))?;
    connection.execute_batch("PRAGMA trusted_schema = OFF;")?;
    Ok(connection)
}

fn initialize(path: &Path) -> Result<()> {
    initialize_with_migrations(path, &embedded_migrations())
}

fn initialize_with_migrations(path: &Path, migrations: &[AxMigration]) -> Result<()> {
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()?.join(path)
    };
    let url = format!(
        "sqlite:{}",
        path.to_str().context("database path must be UTF-8")?
    );
    reject_destination_sidecars(&path)?;
    // Reserve only a NEW file. Never infer a database from process env or .env.
    let file = private_file(&path)?;
    let result = (|| {
        let env = AxEnv::new()
            .with_secret("db_url", url)
            .with_secret("db_dialect", "sqlite");
        let runtime = runtime_from_env(env)?;
        AxMigrationExecutor::apply_migrations(&runtime, migrations)?;
        validate(&open_readonly(&path)?)?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if result.is_err() {
        // Only our newly reserved file is removed; existing destinations never reach here.
        let _ = fs::remove_file(&path);
    }
    result
}

fn require_database_only(connection: &Connection) -> Result<()> {
    let has_media: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name = 'legura_media')",
        [],
        |row| row.get(0),
    )?;
    if has_media {
        let references: bool =
            connection.query_row("SELECT EXISTS(SELECT 1 FROM legura_media)", [], |row| {
                row.get(0)
            })?;
        ensure!(!references, "Database-only backup cannot protect referenced media; media-inclusive backup is required");
    }
    Ok(())
}

fn digest(path: &Path) -> Result<String> {
    regular_file(path)?;
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let size = file.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        hash.update(&buffer[..size]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn private_file(path: &Path) -> Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}

// SQLite's backup API includes committed WAL data; copying the .db file does not.
fn reject_destination_sidecars(target: &Path) -> Result<()> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let sidecar = target.with_file_name(format!(
            "{}{suffix}",
            target
                .file_name()
                .context("database filename is missing")?
                .to_string_lossy()
        ));
        ensure!(
            fs::symlink_metadata(sidecar).is_err(),
            "destination has a SQLite sidecar; choose a different filename"
        );
    }
    Ok(())
}

fn snapshot(source: &Connection, target: &Path) -> Result<()> {
    reject_destination_sidecars(target)?;
    let file = private_file(target)?;
    let result = (|| {
        let mut destination = Connection::open(target)?;
        destination.busy_timeout(Duration::from_secs(5))?;
        {
            let backup = Backup::new(source, &mut destination)?;
            let deadline = Instant::now() + Duration::from_secs(60);
            loop {
                if matches!(backup.step(256)?, StepResult::Done) {
                    break;
                }
                ensure!(
                    Instant::now() < deadline,
                    "snapshot timed out; retry during a quiet period"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        destination.pragma_update(None, "journal_mode", "DELETE")?;
        validate(&destination)?;
        require_database_only(&destination)?;
        drop(destination);
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(target);
    }
    result
}

fn backup(database: &Path, bundle: &Path) -> Result<()> {
    let source = open_readonly(database).context("cannot open source database")?;
    require_database_only(&source)?;
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    builder
        .create(bundle)
        .context("backup directory must not already exist")?;
    let snapshot_path = bundle.join("database.sqlite");
    snapshot(&source, &snapshot_path)?;
    let manifest = Manifest {
        format: 1,
        product: "legura".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        database_sha256: digest(&snapshot_path)?,
    };
    let mut file = private_file(&bundle.join("manifest.json"))?;
    serde_json::to_writer_pretty(&mut file, &manifest)?;
    file.sync_all()?;
    verify(bundle)?;
    Ok(())
}

fn verify(bundle: &Path) -> Result<()> {
    ensure!(
        fs::symlink_metadata(bundle)?.file_type().is_dir(),
        "backup must be a real directory"
    );
    let manifest_path = bundle.join("manifest.json");
    regular_file(&manifest_path)?;
    ensure!(
        fs::metadata(&manifest_path)?.len() <= 4096,
        "manifest too large"
    );
    let manifest: Manifest = serde_json::from_reader(fs::File::open(manifest_path)?)?;
    ensure!(
        manifest.format == 1
            && manifest.product == "legura"
            && legura::backup_compatibility::current_reader_accepts(&manifest.version),
        "unsupported backup format or product version"
    );
    let database = bundle.join("database.sqlite");
    ensure!(
        manifest.database_sha256 == digest(&database)?,
        "backup checksum mismatch"
    );
    // A bundle must be immutable and contain a standalone snapshot, not WAL state.
    for suffix in ["-wal", "-shm", "-journal"] {
        ensure!(
            fs::symlink_metadata(bundle.join(format!("database.sqlite{suffix}"))).is_err(),
            "unexpected SQLite sidecar in backup"
        );
    }
    let connection = open_readonly(&database)?;
    validate(&connection)?;
    require_database_only(&connection)
}

fn restore(bundle: &Path, target: &Path) -> Result<()> {
    verify(bundle)?;
    // create_new inside snapshot refuses existing paths, including symlinks.
    // Keep the trusted bundle immutable during verification and restore.
    snapshot(&open_readonly(&bundle.join("database.sqlite"))?, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Fixture(std::path::PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = env::temp_dir().join(format!(
                "legura-backup-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            let connection = Connection::open(path.join("source.db")).unwrap();
            connection.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE _axonyx_migrations(version TEXT PRIMARY KEY, checksum TEXT);").unwrap();
            for (version, up, down) in MIGRATIONS {
                connection.execute_batch(up).unwrap();
                connection
                    .execute(
                        "INSERT INTO _axonyx_migrations VALUES (?1, ?2)",
                        [version.to_string(), migration_hash(up, down)],
                    )
                    .unwrap();
            }
            connection.execute_batch("INSERT INTO legura_users (id,email,role) VALUES ('owner','owner@example.test','admin'); INSERT INTO legura_credentials VALUES ('owner','owner@example.test','fixture-hash'); INSERT INTO legura_installation (id, site_name, admin_id) VALUES (1,'Fixture','owner'); INSERT INTO legura_posts(id,title,slug,body,status) VALUES ('post','Published','story','Before deletion','published'); INSERT INTO legura_posts(id,title,slug,body,status) VALUES ('draft','Draft','draft','Private','draft');").unwrap();
            Self(path)
        }
        fn path(&self, name: &str) -> std::path::PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn password_reset_replaces_only_the_owner_credential_and_revokes_owner_sessions() {
        let fixture = Fixture::new();
        let path = fixture.path("source.db");
        let old_hash = AxPassword::hash("Old fixture password").unwrap();
        let db = Connection::open(&path).unwrap();
        db.execute("ALTER TABLE _axonyx_migrations ADD COLUMN name TEXT", [])
            .unwrap();
        for migration in embedded_migrations() {
            db.execute(
                "UPDATE _axonyx_migrations SET name = ?1 WHERE version = ?2",
                [&migration.name, &migration.version],
            )
            .unwrap();
        }
        db.execute(
            "UPDATE legura_credentials SET password_hash = ?",
            [&old_hash],
        )
        .unwrap();
        db.execute_batch(
            "INSERT INTO legura_users (id,email,role) VALUES ('other','other@example.test','subscriber');
            INSERT INTO ax_sessions VALUES ('old-session', 'owner', '{}', 1, 1, 2);
            INSERT INTO ax_sessions VALUES ('other-session', 'other', '{}', 1, 1, 2);",
        ).unwrap();
        assert!(reset_password(&path, "too short").is_err());
        assert_eq!(
            db.query_row("SELECT password_hash FROM legura_credentials", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            old_hash
        );
        reset_password(&path, "New fixture password").unwrap();
        let hash: String = db
            .query_row("SELECT password_hash FROM legura_credentials", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(AxPassword::verify("New fixture password", &hash).unwrap());
        assert!(!AxPassword::verify("Old fixture password", &hash).unwrap());
        assert_eq!(
            db.query_row("SELECT id FROM ax_sessions", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "other-session"
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM legura_posts", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
    }

    #[test]
    fn database_only_backup_refuses_media_instead_of_reporting_incomplete_success() {
        let fixture = Fixture::new();
        let source = Connection::open(fixture.path("source.db")).unwrap();
        backup(
            &fixture.path("source.db"),
            &fixture.path("empty-media-backup"),
        )
        .unwrap();
        source
            .execute(
                "INSERT INTO legura_media VALUES (?1, 'local-media', 'image/png', 10, 1, 1, ?2)",
                ["a".repeat(64), "b".repeat(64)],
            )
            .unwrap();
        let result = backup(
            &fixture.path("source.db"),
            &fixture.path("incomplete-backup"),
        );
        assert!(result.unwrap_err().to_string().contains("media-inclusive"));
        assert!(!fixture.path("incomplete-backup").exists());
        // The snapshot-level guard covers a media insert racing initial preflight.
        assert!(snapshot(&source, &fixture.path("incomplete.db")).is_err());
        assert!(!fixture.path("incomplete.db").exists());
        assert_eq!(
            source
                .query_row("SELECT COUNT(*) FROM legura_media", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            1
        );
        let bundle = fixture.path("empty-media-backup");
        let copied = Connection::open(bundle.join("database.sqlite")).unwrap();
        copied
            .execute(
                "INSERT INTO legura_media VALUES (?1, 'local-media', 'image/png', 10, 1, 1, ?2)",
                ["a".repeat(64), "b".repeat(64)],
            )
            .unwrap();
        drop(copied);
        let mut manifest: Manifest =
            serde_json::from_slice(&fs::read(bundle.join("manifest.json")).unwrap()).unwrap();
        manifest.database_sha256 = digest(&bundle.join("database.sqlite")).unwrap();
        fs::write(
            bundle.join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        assert!(verify(&bundle)
            .unwrap_err()
            .to_string()
            .contains("media-inclusive"));
        assert!(restore(&bundle, &fixture.path("incomplete-restored.db")).is_err());
        assert!(!fixture.path("incomplete-restored.db").exists());
    }

    #[test]
    fn local_configuration_is_private_independent_and_never_replaced() {
        let fixture = Fixture::new();
        let root = fixture.path("package");
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("data")).unwrap();
        assert!(configure_local(&root).is_err());
        assert!(!root.join(".env").exists());
        initialize(&root.join("data/legura.db")).unwrap();
        configure_local(&root).unwrap();
        let config = fs::read_to_string(root.join(".env")).unwrap();
        let values: std::collections::HashMap<_, _> = config
            .lines()
            .map(|line| line.split_once('=').unwrap())
            .collect();
        assert_eq!(values.len(), 5);
        for key in ["AX_SECRET_SESSION_KEY", "AX_SECRET_SETUP_TOKEN"] {
            assert_eq!(values[key].len(), 64);
            assert!(values[key].bytes().all(|byte| byte.is_ascii_hexdigit()));
        }
        assert_ne!(
            values["AX_SECRET_SESSION_KEY"],
            values["AX_SECRET_SETUP_TOKEN"]
        );
        assert_eq!(values["AX_SECRET_SESSION_COOKIE_SECURE"], "false");
        assert!(configure_local(&root).is_err());
        assert_eq!(fs::read_to_string(root.join(".env")).unwrap(), config);
        fs::remove_file(root.join(".env")).unwrap();
        fs::write(root.join(".env"), b"").unwrap();
        assert!(configure_local(&root).is_err());
        assert_eq!(fs::metadata(root.join(".env")).unwrap().len(), 0);
    }

    #[test]
    fn https_configuration_uses_external_empty_data_and_never_replaces_secrets() {
        let fixture = Fixture::new();
        let package = fixture.path("program");
        let data = fixture.path("private-data");
        fs::create_dir(&package).unwrap();
        fs::create_dir(&data).unwrap();
        fs::create_dir(data.join("media")).unwrap();
        let database = data.join("legura.db");
        initialize(&database).unwrap();
        let original_database = digest(&database).unwrap();

        configure_https(&package, &data).unwrap();
        let content = fs::read_to_string(package.join(".env")).unwrap();
        let values: std::collections::HashMap<_, _> = content
            .lines()
            .map(|line| line.split_once('=').unwrap())
            .collect();
        assert_eq!(values.len(), 8);
        assert_eq!(values["AX_SECRET_SESSION_COOKIE_SECURE"], "true");
        assert_eq!(values["AX_SECRET_MEDIA_DRIVER"], "local");
        assert_eq!(
            values["AX_SECRET_MEDIA_ROOT"],
            data.canonicalize().unwrap().join("media").to_str().unwrap()
        );
        assert!(values["AX_SECRET_DB_URL"].starts_with("sqlite:"));
        assert!(values["AX_SECRET_DB_URL"].ends_with("legura.db"));
        assert!(values["AX_SECRET_MEDIA_STORE_ID"].starts_with("store-"));
        assert_eq!(values["AX_SECRET_SESSION_KEY"].len(), 64);
        assert_eq!(values["AX_SECRET_SETUP_TOKEN"].len(), 64);
        assert_ne!(
            values["AX_SECRET_SESSION_KEY"],
            values["AX_SECRET_SETUP_TOKEN"]
        );
        assert_eq!(digest(&database).unwrap(), original_database);
        assert!(configure_https(&package, &data).is_err());
        assert_eq!(fs::read_to_string(package.join(".env")).unwrap(), content);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(package.join(".env"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn https_configuration_rejects_existing_data_and_unsafe_paths() {
        let fixture = Fixture::new();
        let package = fixture.path("program");
        let data = fixture.path("private-data");
        fs::create_dir(&package).unwrap();
        fs::create_dir(&data).unwrap();
        fs::create_dir(data.join("media")).unwrap();
        let database = data.join("legura.db");
        initialize(&database).unwrap();
        fs::write(data.join("media/existing"), b"do not mix stores").unwrap();
        assert!(configure_https(&package, &data).is_err());
        assert!(!package.join(".env").exists());
        fs::remove_file(data.join("media/existing")).unwrap();
        let connection = Connection::open(&database).unwrap();
        connection.execute("INSERT INTO legura_posts(id,title,slug,body,status) VALUES ('post','Post','post','Content','draft')", []).unwrap();
        drop(connection);
        assert!(configure_https(&package, &data).is_err());
        assert!(!package.join(".env").exists());
        fs::create_dir(package.join("data")).unwrap();
        assert!(configure_https(&package, &package.join("data")).is_err());
        for path in [
            "/private/new\nAX_SECRET_DB_URL=other",
            "/private/quote\"/file",
            "/private/control\0/file",
        ] {
            assert!(dotenv_path(Path::new(path)).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn https_configuration_rejects_linked_package_data_and_media() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        let package = fixture.path("program");
        let data = fixture.path("private-data");
        fs::create_dir(&package).unwrap();
        fs::create_dir(&data).unwrap();
        fs::create_dir(data.join("media")).unwrap();
        initialize(&data.join("legura.db")).unwrap();

        let package_link = fixture.path("program-link");
        symlink(&package, &package_link).unwrap();
        assert!(configure_https(&package_link, &data).is_err());
        let data_link = fixture.path("data-link");
        symlink(&data, &data_link).unwrap();
        assert!(configure_https(&package, &data_link).is_err());
        fs::rename(data.join("media"), data.join("media-real")).unwrap();
        symlink(data.join("media-real"), data.join("media")).unwrap();
        assert!(configure_https(&package, &data).is_err());
        assert!(!package.join(".env").exists());
    }

    #[test]
    fn initialization_uses_embedded_migrations_and_is_empty() {
        let fixture = Fixture::new();
        let path = fixture.path("fresh.db");
        initialize(&path).unwrap();
        let connection = open_readonly(&path).unwrap();
        validate(&connection).unwrap();
        for table in [
            "legura_users",
            "legura_credentials",
            "legura_installation",
            "legura_posts",
        ] {
            assert_eq!(
                connection
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row
                        .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        let history: (String, String) = connection
            .query_row(
                "SELECT name, applied_at FROM _axonyx_migrations ORDER BY version LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(history.0, "identity");
        assert!(!history.1.is_empty());
    }

    #[test]
    fn legacy_upgrade_rich_restore_and_lossless_rollback() {
        let fixture = Fixture::new();
        let path = fixture.path("legacy.db");
        let migrations = embedded_migrations()[..3].to_vec();
        initialize_with_migrations(&path, &migrations[..2]).unwrap();
        let db = Connection::open(&path).unwrap();
        let original = "<script>literal</script>\nExisting post";
        db.execute("INSERT INTO legura_posts(id,title,slug,body,status) VALUES ('old','Old','old',?1,'published')", [original]).unwrap();
        backup(&path, &fixture.path("old-backup")).unwrap();
        let runtime = runtime_from_env(
            AxEnv::new()
                .with_secret("db_url", format!("sqlite:{}", path.to_str().unwrap()))
                .with_secret("db_dialect", "sqlite"),
        )
        .unwrap();
        assert_eq!(
            AxMigrationExecutor::apply_migrations(&runtime, &migrations)
                .unwrap()
                .len(),
            1
        );
        assert!(AxMigrationExecutor::apply_migrations(&runtime, &migrations)
            .unwrap()
            .is_empty());
        let old: (String, String, Option<String>) = db
            .query_row(
                "SELECT body,content_format,content_document FROM legura_posts WHERE id='old'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(old, (original.into(), "plain-text".into(), None));
        let document = serde_json::json!({"format":"legura-richtext","version":1,"blocks":[
            {"type":"paragraph","children":[
                {"text":"First","marks":["bold"],"link":"https://example.com/first"},
                {"text":" Second","marks":[],"link":"https://example.com/second"}
            ]}
        ]})
        .to_string();
        let columns = legura::content::PostContent::rich(&document)
            .unwrap()
            .storage_columns()
            .unwrap();
        db.execute("INSERT INTO legura_posts(id,title,slug,body,status,content_format,content_document) VALUES ('rich','Rich','rich',?1,'draft',?2,?3)",
            rusqlite::params![columns.body, columns.content_format, columns.content_document]).unwrap();
        backup(&path, &fixture.path("rich-backup")).unwrap();
        restore(
            &fixture.path("rich-backup"),
            &fixture.path("rich-restored.db"),
        )
        .unwrap();
        let restored = open_readonly(&fixture.path("rich-restored.db")).unwrap();
        validate(&restored).unwrap();
        let saved: String = restored
            .query_row(
                "SELECT content_document FROM legura_posts WHERE id='rich'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(saved, columns.content_document.unwrap());
        assert!(
            AxMigrationExecutor::rollback_migration(&runtime, &migrations[2]).is_err(),
            "Rollback must refuse to discard rich documents"
        );
        validate(&db).unwrap();
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name='_legura_richtext_rollback_guard'",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        db.execute("DELETE FROM legura_posts WHERE id='rich'", [])
            .unwrap();
        AxMigrationExecutor::rollback_migration(&runtime, &migrations[2]).unwrap();
        validate(&db).unwrap();
        assert_eq!(
            db.query_row("SELECT body FROM legura_posts WHERE id='old'", [], |row| {
                row.get::<_, String>(0)
            })
            .unwrap(),
            original
        );
        restore(
            &fixture.path("old-backup"),
            &fixture.path("old-restored.db"),
        )
        .unwrap();
        let legacy = open_readonly(&fixture.path("old-restored.db")).unwrap();
        validate(&legacy).unwrap();
        assert_eq!(
            legacy
                .query_row("SELECT count(*) FROM _axonyx_migrations", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            2,
            "Restore must not silently upgrade old snapshots"
        );
    }

    #[test]
    fn migration_rehearsal_only_writes_to_restored_copies() {
        let fixture = Fixture::new();
        let source = fixture.path("active.db");
        let bundle = fixture.path("rehearsal-backup");
        let migrations = embedded_migrations();
        let (baseline, pending) = migrations.split_at(6);
        initialize_with_migrations(&source, baseline).unwrap();
        let original = "Published before the upgrade";
        Connection::open(&source)
            .unwrap()
            .execute(
                "INSERT INTO legura_posts(id,title,slug,body,status) VALUES ('post','Title','post',?1,'published')",
                [original],
            )
            .unwrap();
        let source_hash = digest(&source).unwrap();
        backup(&source, &bundle).unwrap();
        let backup_hash = digest(&bundle.join("database.sqlite")).unwrap();

        let apply = |copy: &Path, plan: &[AxMigration]| {
            let runtime = runtime_from_env(
                AxEnv::new()
                    .with_secret("db_url", format!("sqlite:{}", copy.display()))
                    .with_secret("db_dialect", "sqlite"),
            )
            .unwrap();
            AxMigrationExecutor::apply_migrations(&runtime, plan)
        };
        let assert_post = |db: &Connection| {
            let body: String = db
                .query_row(
                    "SELECT body FROM legura_posts WHERE id='post' AND status='published'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(body, original);
        };

        let failed = fixture.path("failed-rehearsal.db");
        restore(&bundle, &failed).unwrap();
        let mut broken_plan = migrations.clone();
        let broken = &mut broken_plan[baseline.len()];
        broken
            .up_sql
            .push_str("\nINSERT INTO legura_rehearsal_missing_table VALUES (1);");
        broken.checksum = migration_hash(&broken.up_sql, &broken.down_sql);
        let error = apply(&failed, &broken_plan).unwrap_err();
        assert!(error.to_string().contains("db.unknown_resource"), "{error}");
        let failed_db = open_readonly(&failed).unwrap();
        assert_eq!(validate_structure(&failed_db).unwrap(), baseline.len());
        assert!(!failed_db
            .prepare("SELECT 1 FROM sqlite_schema WHERE name='legura_public_theme'")
            .unwrap()
            .exists([])
            .unwrap());
        assert_post(&failed_db);
        assert_eq!(digest(&source).unwrap(), source_hash);
        assert_eq!(
            digest(&bundle.join("database.sqlite")).unwrap(),
            backup_hash
        );

        let upgraded = fixture.path("successful-rehearsal.db");
        restore(&bundle, &upgraded).unwrap();
        assert_eq!(apply(&upgraded, &migrations).unwrap().len(), pending.len());
        let upgraded_db = open_readonly(&upgraded).unwrap();
        validate_current(&upgraded_db).unwrap();
        assert_post(&upgraded_db);
        assert_eq!(digest(&source).unwrap(), source_hash);
        assert_eq!(
            digest(&bundle.join("database.sqlite")).unwrap(),
            backup_hash
        );
        verify(&bundle).unwrap();
    }

    #[test]
    fn rich_backup_refuses_invalid_document() {
        let fixture = Fixture::new();
        let db = Connection::open(fixture.path("source.db")).unwrap();
        db.execute("UPDATE legura_posts SET content_format='legura-richtext',content_document='{}' WHERE id='post'", []).unwrap();
        assert!(backup(&fixture.path("source.db"), &fixture.path("invalid-rich")).is_err());
        assert!(!fixture.path("invalid-rich/manifest.json").exists());
    }

    #[test]
    fn initialization_never_replaces_existing_files_or_sidecars() {
        let fixture = Fixture::new();
        let before = digest(&fixture.path("source.db")).unwrap();
        assert!(initialize(&fixture.path("source.db")).is_err());
        assert_eq!(digest(&fixture.path("source.db")).unwrap(), before);
        fs::write(fixture.path("empty.db"), b"").unwrap();
        assert!(initialize(&fixture.path("empty.db")).is_err());
        for suffix in ["-wal", "-shm", "-journal"] {
            let sidecar = fixture.path(&format!("fresh.db{suffix}"));
            fs::write(&sidecar, b"preserve").unwrap();
            assert!(initialize(&fixture.path("fresh.db")).is_err());
            assert!(!fixture.path("fresh.db").exists());
            assert_eq!(fs::read(&sidecar).unwrap(), b"preserve");
            fs::remove_file(sidecar).unwrap();
        }
    }

    #[test]
    fn initialization_failure_rolls_back_and_removes_only_its_new_file() {
        let fixture = Fixture::new();
        let mut migrations = embedded_migrations();
        migrations[1].up_sql = "INVALID SQL".into();
        assert!(initialize_with_migrations(&fixture.path("failed.db"), &migrations).is_err());
        assert!(!fixture.path("failed.db").exists());
        validate(&open_readonly(&fixture.path("source.db")).unwrap()).unwrap();
        assert!(initialize(&fixture.path("absent-parent/fresh.db")).is_err());
        assert!(!fixture.path("absent-parent").exists());
    }

    #[test]
    fn wal_snapshot_and_restore_recover_deleted_content_and_identity() {
        let fixture = Fixture::new();
        let source = Connection::open(fixture.path("source.db")).unwrap();
        source.execute_batch("PRAGMA wal_autocheckpoint=0; UPDATE legura_posts SET body='Committed in WAL' WHERE id='post';").unwrap();
        assert!(fixture.path("source.db-wal").metadata().unwrap().len() > 0);
        backup(&fixture.path("source.db"), &fixture.path("bundle")).unwrap();
        source
            .execute("DELETE FROM legura_posts WHERE id='post'", [])
            .unwrap();
        restore(&fixture.path("bundle"), &fixture.path("recovered.db")).unwrap();
        let restored = open_readonly(&fixture.path("recovered.db")).unwrap();
        let body: String = restored
            .query_row("SELECT body FROM legura_posts WHERE id='post'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(body, "Committed in WAL");
        let credentials: String = restored
            .query_row("SELECT password_hash FROM legura_credentials", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(credentials, "fixture-hash");
        let drafts: i64 = restored
            .query_row(
                "SELECT count(*) FROM legura_posts WHERE status='draft'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(drafts, 1);
        assert_eq!(
            source
                .query_row(
                    "SELECT count(*) FROM legura_posts WHERE id='post'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );
    }

    #[test]
    fn existing_destinations_are_never_overwritten() {
        let fixture = Fixture::new();
        backup(&fixture.path("source.db"), &fixture.path("bundle")).unwrap();
        assert!(backup(&fixture.path("source.db"), &fixture.path("bundle")).is_err());
        let before = digest(&fixture.path("source.db")).unwrap();
        assert!(restore(&fixture.path("bundle"), &fixture.path("source.db")).is_err());
        assert_eq!(digest(&fixture.path("source.db")).unwrap(), before);
    }

    #[test]
    fn corruption_and_incomplete_bundles_fail_before_creating_target() {
        let fixture = Fixture::new();
        backup(&fixture.path("source.db"), &fixture.path("bundle")).unwrap();
        fs::write(fixture.path("bundle/database.sqlite"), b"corrupted").unwrap();
        assert!(restore(&fixture.path("bundle"), &fixture.path("recovered.db")).is_err());
        assert!(!fixture.path("recovered.db").exists());
        fs::remove_file(fixture.path("bundle/manifest.json")).unwrap();
        assert!(verify(&fixture.path("bundle")).is_err());
    }

    #[test]
    fn incompatible_schema_missing_source_and_sidecars_are_rejected() {
        let fixture = Fixture::new();
        assert!(backup(&fixture.path("absent.db"), &fixture.path("absent-bundle")).is_err());
        assert!(!fixture.path("absent.db").exists());
        backup(&fixture.path("source.db"), &fixture.path("bundle")).unwrap();
        fs::write(fixture.path("bundle/database.sqlite-wal"), b"unexpected").unwrap();
        assert!(verify(&fixture.path("bundle")).is_err());
        let source = Connection::open(fixture.path("source.db")).unwrap();
        source
            .execute("UPDATE _axonyx_migrations SET checksum='wrong'", [])
            .unwrap();
        assert!(backup(&fixture.path("source.db"), &fixture.path("incompatible")).is_err());
        assert!(!fixture.path("incompatible/manifest.json").exists());
    }

    #[test]
    fn restore_refuses_orphaned_destination_wal() {
        let fixture = Fixture::new();
        backup(&fixture.path("source.db"), &fixture.path("bundle")).unwrap();
        fs::write(fixture.path("recovered.db-wal"), b"preserve me").unwrap();
        assert!(restore(&fixture.path("bundle"), &fixture.path("recovered.db")).is_err());
        assert!(!fixture.path("recovered.db").exists());
        assert_eq!(
            fs::read(fixture.path("recovered.db-wal")).unwrap(),
            b"preserve me"
        );
    }

    #[test]
    fn foreign_key_damage_and_unknown_format_are_rejected() {
        let fixture = Fixture::new();
        backup(&fixture.path("source.db"), &fixture.path("bundle")).unwrap();
        let manifest = fixture.path("bundle/manifest.json");
        let mut data: Manifest =
            serde_json::from_reader(fs::File::open(&manifest).unwrap()).unwrap();
        data.format = 2;
        fs::write(&manifest, serde_json::to_vec(&data).unwrap()).unwrap();
        assert!(restore(&fixture.path("bundle"), &fixture.path("recovered.db")).is_err());
        assert!(!fixture.path("recovered.db").exists());
        let source = Connection::open(fixture.path("source.db")).unwrap();
        source
            .execute_batch(
                "PRAGMA foreign_keys=OFF; UPDATE legura_credentials SET user_id='missing';",
            )
            .unwrap();
        assert!(backup(&fixture.path("source.db"), &fixture.path("broken")).is_err());
        assert!(!fixture.path("broken/manifest.json").exists());
    }

    #[cfg(unix)]
    #[test]
    fn permissions_and_symlink_targets() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let fixture = Fixture::new();
        backup(&fixture.path("source.db"), &fixture.path("bundle")).unwrap();
        assert_eq!(
            fs::metadata(fixture.path("bundle"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(fixture.path("bundle/database.sqlite"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        symlink(fixture.path("source.db"), fixture.path("linked.db")).unwrap();
        assert!(initialize(&fixture.path("linked.db")).is_err());
        assert!(backup(&fixture.path("linked.db"), &fixture.path("linked-bundle")).is_err());
        assert!(restore(&fixture.path("bundle"), &fixture.path("linked.db")).is_err());
        initialize(&fixture.path("fresh.db")).unwrap();
        assert_eq!(
            fs::metadata(fixture.path("fresh.db"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        let root = fixture.path("package");
        fs::create_dir(&root).unwrap();
        symlink(&fixture.0, root.join("data")).unwrap();
        assert!(configure_local(&root).is_err());
        fs::remove_file(root.join("data")).unwrap();
        fs::create_dir(root.join("data")).unwrap();
        initialize(&root.join("data/legura.db")).unwrap();
        symlink(fixture.path("source.db"), root.join(".env")).unwrap();
        assert!(configure_local(&root).is_err());
        fs::remove_file(root.join(".env")).unwrap();
        configure_local(&root).unwrap();
        assert_eq!(
            fs::metadata(root.join(".env"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}
