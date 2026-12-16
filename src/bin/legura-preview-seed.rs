use anyhow::{ensure, Result};
use rusqlite::{params, Connection, OpenFlags};

fn main() -> Result<()> {
    ensure!(
        std::env::var("RENDER_SERVICE_NAME").as_deref() == Ok("legura-dinamik-preview"),
        "this executable is only for the Dinamik Plus preview service"
    );
    let mut database =
        Connection::open_with_flags("data/render-preview.db", OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let transaction = database.transaction()?;
    transaction.execute(
        "UPDATE legura_public_theme SET theme = 'dinamik'
         WHERE id = 1 AND theme = 'default'
           AND NOT EXISTS (SELECT 1 FROM legura_installation WHERE id = 1)",
        [],
    )?;
    let body = "Ovo je probna Dinamik Plus stranica za poredjenje rasporeda. Obe verzije koriste isti naslov, tekst, zaglavlje i footer. Menja se samo sirina prostora za sadrzaj.\n\nRasveta oblikuje dozivljaj prostora. Od visilice iznad stola do svetla za dvoriste, ista prica moze da se prikaze u uzem rasporedu za citanje ili u siroj postavci za izlog.";
    for (id, slug, layout) in [
        (
            "da085c5a-a16f-4fac-906d-e50b25f77de1",
            "demo-standard",
            "standard",
        ),
        ("da085c5a-a16f-4fac-906d-e50b25f77de2", "demo-wide", "wide"),
    ] {
        transaction.execute(
            "INSERT INTO legura_pages (id, title, slug, body, status, layout_id)
             SELECT ?1, 'Dinamik Plus: probna stranica', ?2, ?3, 'published', ?4
             WHERE NOT EXISTS (SELECT 1 FROM legura_installation WHERE id = 1)
             ON CONFLICT DO NOTHING",
            params![id, slug, body, layout],
        )?;
    }
    transaction.commit()?;
    Ok(())
}
