use anyhow::{ensure, Result};
use rusqlite::{Connection, OpenFlags};

fn main() -> Result<()> {
    ensure!(
        std::env::var("RENDER_SERVICE_NAME").as_deref() == Ok("legura-dinamik-preview"),
        "this executable is only for the Dinamik Plus preview service"
    );
    let database =
        Connection::open_with_flags("data/render-preview.db", OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    database.execute(
        "UPDATE legura_public_theme SET theme = 'dinamik'
         WHERE id = 1 AND theme = 'default'
           AND NOT EXISTS (SELECT 1 FROM legura_installation WHERE id = 1)",
        [],
    )?;
    Ok(())
}
