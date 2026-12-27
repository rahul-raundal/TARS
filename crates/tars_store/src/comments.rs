//! The comments of a page.

use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use tars_core::{Comments, PageId};

use crate::{
    Database, Result, StoreError,
    vault::{Keys, vault_of},
};

#[derive(Serialize, Deserialize)]
struct Stored<T> {
    v: u32,
    #[serde(flatten)]
    comments: T,
}

fn about(page: PageId) -> String {
    format!("tars comments 1 {page}")
}

pub(crate) fn read_comments(
    connection: &Connection,
    keys: &Keys,
    page: PageId,
) -> Result<Comments> {
    let found: Option<(Vec<u8>, Option<i64>)> = connection
        .prepare_cached("SELECT data, vault_id FROM page_comments WHERE page_id = ?1")?
        .query_row([page.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    let Some((data, vault)) = found else {
        return Ok(Comments::default());
    };
    let stored = match vault {
        Some(vault) => serde_json::from_slice(&keys.get(vault)?.open(&about(page), &data)?),
        None => serde_json::from_slice(&data),
    };
    // The message of the error could have some of a comment in it.
    let stored: Stored<Comments> = stored.map_err(|_| StoreError::Damaged)?;
    Ok(stored.comments)
}

pub(crate) fn write_comments(
    connection: &Connection,
    keys: &Keys,
    page: PageId,
    comments: &Comments,
) -> Result<()> {
    let id = page.to_string();
    if comments.is_empty() {
        connection.execute("DELETE FROM page_comments WHERE page_id = ?1", [id])?;
        return Ok(());
    }
    let vault = vault_of(connection, page)?;
    let mut data = serde_json::to_vec(&Stored { v: 1, comments })?;
    if let Some(vault) = vault {
        data = keys.get(vault)?.seal(&about(page), &data)?;
    }
    connection
        .prepare_cached(
            "INSERT INTO page_comments (page_id, vault_id, data) VALUES (?1, ?2, ?3)
             ON CONFLICT (page_id) DO UPDATE SET
                 vault_id = excluded.vault_id, data = excluded.data",
        )?
        .execute(params![id, vault, data])?;
    Ok(())
}

impl Database {
    pub fn comments(&self, page: PageId) -> Result<Comments> {
        read_comments(&self.connection, &self.keys, page)
    }

    pub fn save_comments(&mut self, page: PageId, comments: &Comments) -> Result<()> {
        write_comments(&self.connection, &self.keys, page, comments)
    }
}
