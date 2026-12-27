//! Spark's content settings boundary: current authority and activation on every call.
use crate::spark_seo::{resolve, SeoOptions};
use axonyx_runtime::native_response::{
    AxNativeBinaryResponse, AxNativeResponseError, MAX_NATIVE_BINARY_BYTES,
};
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

fn active_role(db: &Connection, actor_id: &str) -> rusqlite::Result<Option<String>> {
    db.query_row(
        "SELECT role FROM legura_users WHERE id=? AND status='active'",
        [actor_id],
        |row| row.get(0),
    )
    .optional()
}

fn inspect(db: &Connection, input: &Selection) -> rusqlite::Result<Settings> {
    let mut result = Settings {
        authorized: active_role(db, &input.actor_id)?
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
    let Some(options) = validate_options(&mut result, input.options) else {
        return Ok(result);
    };
    tx.execute(&format!("INSERT INTO {}(content_id,title,description,noindex) VALUES (?1,?2,?3,?4) ON CONFLICT(content_id) DO UPDATE SET title=excluded.title,description=excluded.description,noindex=excluded.noindex", selection.collection.settings()), params![selection.content_id, options.title, options.description, options.noindex])?;
    tx.commit()?;
    result.values = options;
    Ok(result)
}

fn validate_options(result: &mut Settings, input: SeoOptions) -> Option<SeoOptions> {
    match input.clone().validate() {
        Ok(options) => Some(options),
        Err(error) => {
            result.valid = false;
            result.values = input;
            result.errors = error
                .0
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect();
            None
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HomeSave {
    actor_id: String,
    title: String,
    description: String,
}

fn home_options(db: &Connection) -> rusqlite::Result<SeoOptions> {
    db.query_row(
        "SELECT title,description FROM legura_home_seo WHERE id=1",
        [],
        |row| {
            Ok(SeoOptions {
                title: row.get(0)?,
                description: row.get(1)?,
                ..SeoOptions::default()
            })
        },
    )
    .optional()
    .map(|options| options.unwrap_or_default())
}

fn inspect_home(db: &Connection, actor_id: &str) -> rusqlite::Result<Settings> {
    let mut result = Settings {
        authorized: active_role(db, actor_id)?
            .as_deref()
            .is_some_and(crate::authorization::allows_administration),
        ..Settings::default()
    };
    if result.authorized && enabled(db)? {
        result.available = true;
        result.found = true;
        result.valid = true;
        result.location = "/admin/seo/home".into();
        result.values = home_options(db)?;
    }
    Ok(result)
}

fn save_home(db: &mut Connection, input: HomeSave) -> rusqlite::Result<Settings> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut result = inspect_home(&tx, &input.actor_id)?;
    if !result.valid {
        return Ok(result);
    }
    let Some(options) = validate_options(
        &mut result,
        SeoOptions {
            title: input.title,
            description: input.description,
            ..SeoOptions::default()
        },
    ) else {
        return Ok(result);
    };
    if options.title.is_empty() && options.description.is_empty() {
        tx.execute("DELETE FROM legura_home_seo WHERE id=1", [])?;
    } else {
        tx.execute(
            "INSERT INTO legura_home_seo(id,title,description) VALUES (1,?1,?2)
             ON CONFLICT(id) DO UPDATE SET title=excluded.title,description=excluded.description",
            params![options.title, options.description],
        )?;
    }
    tx.commit()?;
    result.values = options;
    Ok(result)
}

#[derive(Deserialize, Serialize)]
struct HomeMetadata {
    title: String,
    description: Option<String>,
}

fn home_presentation(db: &mut Connection) -> anyhow::Result<HomeMetadata> {
    let tx = db.transaction()?;
    let (site_title, tagline): (String, String) = tx.query_row(
        "SELECT COALESCE(i.site_name,'Legura'),s.tagline FROM legura_general_settings s
         LEFT JOIN legura_installation i ON i.id=s.id WHERE s.id=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let options = if enabled(&tx)? {
        home_options(&tx)?
    } else {
        SeoOptions::default()
    };
    let metadata = resolve(&site_title, &site_title, &tagline, options)?;
    tx.commit()?;
    Ok(HomeMetadata {
        title: metadata.title,
        description: metadata.description,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicSelection {
    collection: Collection,
    slug: String,
    excerpt: String,
    #[serde(default)]
    image_src: String,
}

#[derive(Deserialize, Serialize)]
struct Presentation {
    title: String,
    description: Option<String>,
    canonical: Option<String>,
    robots: Option<String>,
    share_title: Option<String>,
    share_description: Option<String>,
    share_url: Option<String>,
    share_type: Option<String>,
    share_image: Option<String>,
    share_card: Option<String>,
}

// The caller supplies the existing public-image grant's output, never a media
// library URL or arbitrary user-provided image. Keep absolute URLs on site_address.
fn share_image_url(address: &str, slug: &str, src: &str) -> Option<String> {
    if address.is_empty() || !crate::general_settings::valid_address(address) {
        return None;
    }
    let id = src.strip_prefix(&format!("/api/post-images/{slug}/"))?;
    if id.len() != 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    crate::public_metadata::content_canonical(
        address,
        &crate::public_metadata::Collection::Posts,
        slug,
    )?;
    let mut url = url::Url::parse(address).ok()?;
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(["api", "post-images", slug, id]);
    Some(url.into())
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
    let share_image = if active && matches!(input.collection, Collection::Posts) {
        let candidate = share_image_url(&address, &input.slug, &input.image_src);
        let selected = if candidate.is_some() {
            db.prepare("SELECT 1 FROM legura_post_images WHERE post_id=?1 AND media_id=?2")?
                .exists(params![
                    id,
                    input.image_src.rsplit('/').next().unwrap_or_default()
                ])?
        } else {
            false
        };
        candidate.filter(|_| selected)
    } else {
        None
    };
    make_presentation(
        input,
        title,
        site_title,
        address,
        active,
        options,
        share_image,
    )
    .map(Some)
}

fn make_presentation(
    input: PublicSelection,
    title: String,
    site_title: String,
    address: String,
    active: bool,
    options: SeoOptions,
    share_image: Option<String>,
) -> anyhow::Result<Presentation> {
    let metadata = resolve(&title, &site_title, &input.excerpt, options)?;
    let collection = match input.collection {
        Collection::Posts => crate::public_metadata::Collection::Posts,
        Collection::Pages => crate::public_metadata::Collection::Pages,
    };
    let canonical = crate::public_metadata::content_canonical(&address, &collection, &input.slug);
    Ok(Presentation {
        share_title: active.then(|| metadata.title.clone()),
        share_description: if active {
            metadata.description.clone()
        } else {
            None
        },
        share_url: if active { canonical.clone() } else { None },
        share_type: active.then(|| {
            match input.collection {
                Collection::Posts => "article",
                Collection::Pages => "website",
            }
            .into()
        }),
        share_card: active.then(|| {
            if share_image.is_some() {
                "summary_large_image"
            } else {
                "summary"
            }
            .into()
        }),
        share_image,
        title: metadata.title,
        description: metadata.description,
        canonical,
        robots: active.then(|| metadata.robots.into()),
    })
}

fn public_sitemap(db: &mut Connection) -> Result<AxNativeBinaryResponse, AxNativeResponseError> {
    let unavailable = |_| AxNativeResponseError::Unavailable;
    let tx = db.transaction().map_err(unavailable)?;
    if !enabled(&tx).map_err(unavailable)? {
        return Err(AxNativeResponseError::NotFound);
    }
    let address: String = tx
        .query_row(
            "SELECT site_address FROM legura_general_settings WHERE id=1",
            [],
            |r| r.get(0),
        )
        .map_err(unavailable)?;
    let xml =
        crate::spark_seo::sitemap(&tx, &address).map_err(|_| AxNativeResponseError::Unavailable)?;
    tx.commit().map_err(unavailable)?;
    AxNativeBinaryResponse::xml(xml.into_bytes())
}

pub fn register(
    registry: &mut AxNativeRegistry,
    env: &AxEnv,
    base: &Path,
) -> Result<(), AxNativeError> {
    let path = crate::bricktory::database_path(env, base)?;
    let home_load_path = path.clone();
    registry.register("legura.spark.home_load", move |actor_id: String| {
        inspect_home(
            &crate::bricktory::open_database(&home_load_path)?,
            &actor_id,
        )
        .map_err(|_| AxNativeError::Rejected)
    })?;
    let home_save_path = path.clone();
    registry.register("legura.spark.home_save", move |input: HomeSave| {
        save_home(
            &mut crate::bricktory::open_database(&home_save_path)?,
            input,
        )
        .map_err(|_| AxNativeError::Rejected)
    })?;
    let home_public_path = path.clone();
    registry.register("legura.spark.home_presentation", move |_: ()| {
        home_presentation(&mut crate::bricktory::open_database(&home_public_path)?)
            .map_err(|_| AxNativeError::Rejected)
    })?;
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
    let sitemap_path = path.clone();
    registry.register_public_response(
        "legura.spark.sitemap",
        MAX_NATIVE_BINARY_BYTES,
        move |_: ()| {
            let mut db = crate::bricktory::open_database(&sitemap_path)
                .map_err(|_| AxNativeResponseError::Unavailable)?;
            public_sitemap(&mut db)
        },
    )?;
    registry.register(
        "legura.spark.presentation",
        move |input: PublicSelection| {
            presentation(&crate::bricktory::open_database(&path)?, input)
                .map_err(|_| AxNativeError::Rejected)
        },
    )
}

fn pg_options(
    db: &mut impl postgres::GenericClient,
    target: Option<(Collection, &str)>,
) -> Result<SeoOptions, postgres::Error> {
    let row = if let Some((collection, id)) = target {
        db.query_opt(
            &format!(
                "SELECT title,description,noindex FROM {} WHERE content_id=$1",
                collection.settings()
            ),
            &[&id],
        )?
    } else {
        db.query_opt(
            "SELECT title,description,0 FROM legura_home_seo WHERE id=1",
            &[],
        )?
    };
    Ok(row
        .map(|row| SeoOptions {
            title: row.get(0),
            description: row.get(1),
            noindex: row.get::<_, i32>(2) == 1,
        })
        .unwrap_or_default())
}

fn pg_inspect(
    db: &mut impl postgres::GenericClient,
    actor: &str,
    target: Option<(Collection, &str)>,
    writing: bool,
) -> Result<Settings, postgres::Error> {
    let role = crate::postgres_local::active_role(db, actor, writing)?;
    let authorized = role.as_deref().is_some_and(if target.is_some() {
        crate::authorization::allows_content
    } else {
        crate::authorization::allows_administration
    });
    let mut result = Settings {
        authorized,
        ..Settings::default()
    };
    if !authorized {
        return Ok(result);
    }
    result.available = crate::plugins::pg_enabled(db, "spark", false)?;
    if !result.available {
        return Ok(result);
    }
    result.location = if let Some((collection, id)) = target {
        let lock = if writing { " FOR UPDATE" } else { "" };
        if db
            .query_opt(
                &format!(
                    "SELECT 1 FROM {} WHERE id=$1 AND trashed=0{lock}",
                    collection.content()
                ),
                &[&id],
            )?
            .is_none()
        {
            return Ok(result);
        }
        let name = match collection {
            Collection::Posts => "posts",
            Collection::Pages => "pages",
        };
        let mut url = url::Url::parse("http://legura.invalid/").expect("fixed local URL");
        url.path_segments_mut()
            .expect("fixed URL supports path segments")
            .extend(["admin", "seo", name, id]);
        url.path().into()
    } else {
        "/admin/seo/home".into()
    };
    result.found = true;
    result.valid = true;
    result.values = pg_options(db, target)?;
    Ok(result)
}

fn pg_save(
    db: &crate::postgres_local::Database,
    actor: &str,
    target: Option<(Collection, &str)>,
    input: SeoOptions,
) -> Result<Settings, AxNativeError> {
    use crate::postgres_local::rejected;
    let mut connection = db.connect()?;
    let mut tx = connection.transaction().map_err(rejected)?;
    tx.batch_execute("LOCK TABLE legura_plugins IN SHARE MODE")
        .map_err(rejected)?;
    let mut result = pg_inspect(&mut tx, actor, target, true).map_err(rejected)?;
    if !result.valid {
        return Ok(result);
    }
    let Some(options) = validate_options(&mut result, input) else {
        return Ok(result);
    };
    if let Some((collection, id)) = target {
        tx.execute(&format!("INSERT INTO {}(content_id,title,description,noindex) VALUES ($1,$2,$3,$4) ON CONFLICT(content_id) DO UPDATE SET title=excluded.title,description=excluded.description,noindex=excluded.noindex", collection.settings()), &[&id,&options.title,&options.description,&i32::from(options.noindex)]).map_err(rejected)?;
    } else if options.title.is_empty() && options.description.is_empty() {
        tx.execute("DELETE FROM legura_home_seo WHERE id=1", &[])
            .map_err(rejected)?;
    } else {
        tx.execute("INSERT INTO legura_home_seo(id,title,description) VALUES (1,$1,$2) ON CONFLICT(id) DO UPDATE SET title=excluded.title,description=excluded.description", &[&options.title,&options.description]).map_err(rejected)?;
    }
    tx.commit().map_err(rejected)?;
    result.values = options;
    Ok(result)
}

pub fn register_postgres(
    registry: &mut AxNativeRegistry,
    db: crate::postgres_local::Database,
) -> Result<(), AxNativeError> {
    use crate::{plugins::pg_enabled, postgres_local::rejected};
    let home_load = db.clone();
    registry.register("legura.spark.home_load", move |actor: String| {
        pg_inspect(&mut *home_load.connect()?, &actor, None, false).map_err(rejected)
    })?;
    let home_save = db.clone();
    registry.register("legura.spark.home_save", move |input: HomeSave| {
        pg_save(
            &home_save,
            &input.actor_id,
            None,
            SeoOptions {
                title: input.title,
                description: input.description,
                ..SeoOptions::default()
            },
        )
    })?;
    let home_public = db.clone();
    registry.register("legura.spark.home_presentation", move |_: ()| {
        let mut connection = home_public.connect()?;
        let row = connection.query_one("SELECT COALESCE(i.site_name,'Legura'),s.tagline FROM legura_general_settings s LEFT JOIN legura_installation i ON i.id=s.id WHERE s.id=1", &[]).map_err(rejected)?;
        let options = if pg_enabled(&mut *connection, "spark", false).map_err(rejected)? { pg_options(&mut *connection, None).map_err(rejected)? } else { SeoOptions::default() };
        let metadata = resolve(row.get(0), row.get(0), row.get(1), options).map_err(|_| AxNativeError::Rejected)?;
        Ok::<_, AxNativeError>(HomeMetadata { title: metadata.title, description: metadata.description })
    })?;
    let load = db.clone();
    registry.register("legura.spark.load", move |input: Selection| {
        pg_inspect(
            &mut *load.connect()?,
            &input.actor_id,
            Some((input.collection, &input.content_id)),
            false,
        )
        .map_err(rejected)
    })?;
    let save = db.clone();
    registry.register("legura.spark.save", move |input: Save| {
        pg_save(
            &save,
            &input.actor_id,
            Some((input.collection, &input.content_id)),
            input.options,
        )
    })?;
    let enabled_db = db.clone();
    registry.register("legura.spark.enabled", move |_: ()| {
        pg_enabled(&mut *enabled_db.connect()?, "spark", false).map_err(rejected)
    })?;
    let sitemap = db.clone();
    registry.register_public_response(
        "legura.spark.sitemap",
        MAX_NATIVE_BINARY_BYTES,
        move |_: ()| {
            let unavailable = |_| AxNativeResponseError::Unavailable;
            let mut connection = sitemap
                .connect()
                .map_err(|_| AxNativeResponseError::Unavailable)?;
            let mut tx = connection
                .build_transaction()
                .isolation_level(postgres::IsolationLevel::RepeatableRead)
                .read_only(true)
                .start()
                .map_err(unavailable)?;
            if !pg_enabled(&mut tx, "spark", false).map_err(unavailable)? {
                return Err(AxNativeResponseError::NotFound);
            }
            let address: String = tx
                .query_one(
                    "SELECT site_address FROM legura_general_settings WHERE id=1",
                    &[],
                )
                .map_err(unavailable)?
                .get(0);
            let rows = tx
                .query(crate::spark_seo::SITEMAP_QUERY, &[])
                .map_err(unavailable)?;
            let xml = crate::spark_seo::sitemap_from_rows(
                &address,
                rows.into_iter().map(|row| Ok((row.get(0), row.get(1)))),
            )
            .map_err(|_| AxNativeResponseError::Unavailable)?;
            tx.commit().map_err(unavailable)?;
            AxNativeBinaryResponse::xml(xml.into_bytes())
        },
    )?;
    registry.register("legura.spark.presentation", move |input: PublicSelection| -> Result<Option<Presentation>, AxNativeError> {
        let mut connection = db.connect()?;
        let mut tx = connection.build_transaction().isolation_level(postgres::IsolationLevel::RepeatableRead).read_only(true).start().map_err(rejected)?;
        let Some(row) = tx.query_opt(&format!("SELECT id,title FROM {} WHERE slug=$1 AND status='published' AND trashed=0", input.collection.content()), &[&input.slug]).map_err(rejected)? else { return Ok(None); };
        let id: String = row.get(0);
        let site = tx.query_one("SELECT COALESCE(i.site_name,'Legura'),s.site_address FROM legura_general_settings s LEFT JOIN legura_installation i ON i.id=s.id WHERE s.id=1", &[]).map_err(rejected)?;
        let address: String = site.get(1);
        let active = pg_enabled(&mut tx, "spark", false).map_err(rejected)?;
        let options = if active { pg_options(&mut tx, Some((input.collection, &id))).map_err(rejected)? } else { SeoOptions::default() };
        let mut shared = None;
        if active && matches!(input.collection, Collection::Posts) {
            let candidate = share_image_url(&address, &input.slug, &input.image_src);
            if candidate.is_some() && tx.query_opt("SELECT 1 FROM legura_post_images WHERE post_id=$1 AND media_id=$2", &[&id,&input.image_src.rsplit('/').next().unwrap_or_default()]).map_err(rejected)?.is_some() {
                shared = candidate;
            }
        }
        let result = make_presentation(input, row.get(1), site.get(0), address, active, options, shared).map_err(|_| AxNativeError::Rejected)?;
        tx.commit().map_err(rejected)?;
        Ok(Some(result))
    })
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
    fn homepage_overrides_require_active_administration_and_reset_independently() {
        let mut db = fixture();
        let input = |actor: &str, title: &str, description: &str| HomeSave {
            actor_id: actor.into(),
            title: title.into(),
            description: description.into(),
        };
        db.execute(
            "UPDATE legura_general_settings SET tagline='Site tagline'",
            [],
        )
        .unwrap();
        let defaults = home_presentation(&mut db).unwrap();
        assert_eq!(defaults.title, "Site");
        assert_eq!(defaults.description.as_deref(), Some("Site tagline"));

        for actor in ["editor", "subscriber", "disabled", "missing"] {
            assert!(!inspect_home(&db, actor).unwrap().authorized);
            assert!(
                !save_home(&mut db, input(actor, "Rejected", ""))
                    .unwrap()
                    .authorized
            );
        }
        assert!(
            save_home(&mut db, input("admin", " Custom   home ", ""))
                .unwrap()
                .valid
        );
        let title_only = home_presentation(&mut db).unwrap();
        assert_eq!(title_only.title, "Custom home");
        assert_eq!(title_only.description.as_deref(), Some("Site tagline"));
        assert!(
            !save_home(&mut db, input("admin", "", &"x".repeat(321)))
                .unwrap()
                .valid
        );
        assert_eq!(home_presentation(&mut db).unwrap().title, "Custom home");

        db.execute("UPDATE legura_plugins SET enabled=0 WHERE id='spark'", [])
            .unwrap();
        assert!(
            !save_home(&mut db, input("admin", "Rejected", ""))
                .unwrap()
                .available
        );
        assert_eq!(home_presentation(&mut db).unwrap().title, "Site");
        db.execute("UPDATE legura_plugins SET enabled=1 WHERE id='spark'", [])
            .unwrap();
        assert_eq!(
            inspect_home(&db, "admin").unwrap().values.title,
            "Custom home"
        );
        assert!(
            save_home(&mut db, input("admin", "", "Custom description"))
                .unwrap()
                .valid
        );
        let description_only = home_presentation(&mut db).unwrap();
        assert_eq!(description_only.title, "Site");
        assert_eq!(
            description_only.description.as_deref(),
            Some("Custom description")
        );

        let (_, _, down) = crate::database_contract::MIGRATIONS.last().unwrap();
        let rollback = db.transaction().unwrap();
        assert!(rollback.execute_batch(down).is_err());
        rollback.rollback().unwrap();
        assert!(save_home(&mut db, input("admin", " ", " ")).unwrap().valid);
        db.execute_batch(down).unwrap();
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
                    image_src: String::new(),
                },
            )
            .unwrap()
        };
        let metadata = read(&db).unwrap();
        assert_eq!(metadata.title, "Custom title");
        assert_eq!(metadata.robots.as_deref(), Some("noindex, follow"));
        assert_eq!(metadata.share_title.as_deref(), Some("Custom title"));
        assert_eq!(
            metadata.share_description.as_deref(),
            Some("Custom description")
        );
        assert_eq!(metadata.share_type.as_deref(), Some("article"));
        assert_eq!(metadata.share_card.as_deref(), Some("summary"));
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
        assert!(
            metadata.share_title.is_none()
                && metadata.share_url.is_none()
                && metadata.share_image.is_none()
                && metadata.share_card.is_none()
        );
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

    #[test]
    fn sharing_images_use_only_the_exact_public_post_path_and_configured_base() {
        let id = "a".repeat(64);
        let src = format!("/api/post-images/story/{id}");
        assert_eq!(
            share_image_url("https://example.test/journal/", "story", &src),
            Some(format!(
                "https://example.test/journal/api/post-images/story/{id}"
            ))
        );
        for candidate in [
            format!("/api/media/{id}"),
            format!("/api/post-images/other/{id}"),
            format!("{src}?secret=1"),
            format!("//evil.test{src}"),
            format!("https://evil.test{src}"),
            format!("{src}/extra"),
            "/api/post-images/story/invalid".into(),
        ] {
            assert!(share_image_url("https://example.test", "story", &candidate).is_none());
        }
        assert!(share_image_url("", "story", &src).is_none());
        let db = fixture();
        let read = || {
            presentation(
                &db,
                PublicSelection {
                    collection: Collection::Posts,
                    slug: "story".into(),
                    excerpt: "Public excerpt".into(),
                    image_src: src.clone(),
                },
            )
            .unwrap()
            .unwrap()
        };
        assert!(read().share_image.is_none());
        db.execute("INSERT INTO legura_media(id,store_id,content_type,byte_size,width,height,sha256) VALUES (?1,'local-media','image/png',1,1,1,?1)",[&id]).unwrap();
        db.execute("INSERT INTO legura_post_images(post_id,media_id,alt) VALUES ('post',?1,'Public image')",[&id]).unwrap();
        let metadata = presentation(
            &db,
            PublicSelection {
                collection: Collection::Posts,
                slug: "story".into(),
                excerpt: "Public excerpt".into(),
                image_src: src.clone(),
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            metadata.share_image,
            Some(format!("https://example.test/api/post-images/story/{id}"))
        );
        assert_eq!(metadata.share_card.as_deref(), Some("summary_large_image"));
        db.execute("DELETE FROM legura_post_images WHERE post_id='post'", [])
            .unwrap();
        assert!(read().share_image.is_none());
    }

    #[test]
    fn registered_sitemap_is_current_xml_without_session_or_host_authority() -> anyhow::Result<()> {
        use axonyx_runtime::backend::{AxDatabaseRuntime, AxRuntimeEnvAccess, MemoryAdapter};
        use axonyx_runtime::server::AxHttpRequest;
        let db = fixture();
        let path = std::env::temp_dir().join(format!(
            "legura-sitemap-{}-{}.db",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        db.backup("main", &path, None)?;
        drop(db);
        let mut db = Connection::open(&path)?;
        let env = AxEnv::new()
            .with_secret("db_dialect", "sqlite")
            .with_secret("db_transport", "direct")
            .with_secret("db_url", format!("sqlite://{}", path.to_string_lossy()));
        let mut registry = AxNativeRegistry::default();
        register(&mut registry, &env, Path::new("."))?;
        let runtime = AxDatabaseRuntime::new(env, MemoryAdapter).with_native_functions(registry);
        let request = AxHttpRequest::new("GET", "/sitemap.xml")
            .with_header("Host", "attacker.invalid")
            .with_header("If-None-Match", "*");
        let read = || {
            runtime
                .runtime_native_public_response(
                    &request,
                    "legura.spark.sitemap",
                    serde_json::Value::Null,
                )
                .unwrap()
        };
        let response = read();
        assert_eq!(response.status, 200);
        assert_eq!(response.content_type, "application/xml; charset=utf-8");
        assert_eq!(
            response.header_value("Cache-Control"),
            Some("private, no-store")
        );
        let xml = String::from_utf8(response.body.into_bytes())?;
        assert!(xml.contains("https://example.test/posts/story"));
        assert!(!xml.contains("attacker.invalid") && !xml.contains("/pages/about"));
        save(&mut db, change("admin", Collection::Posts, "post"))?;
        assert!(!String::from_utf8(read().body.into_bytes())?.contains("/posts/story"));
        db.execute("UPDATE legura_plugins SET enabled=0 WHERE id='spark'", [])?;
        assert_eq!(read().status, 404);
        db.execute("UPDATE legura_plugins SET enabled=1 WHERE id='spark'", [])?;
        db.execute("UPDATE legura_general_settings SET site_address=''", [])?;
        let failed = read();
        assert_eq!(failed.status, 500);
        assert_eq!(failed.body.into_bytes(), b"binary response unavailable");
        drop(runtime);
        drop(db);
        std::fs::remove_file(path)?;
        Ok(())
    }
}
