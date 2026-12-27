//! Saves many new pages at once.

use tars_core::{Block, Folder, NoteSummary, PageFacts, StoredFile};
use tars_data::{RowValues, Schema};

use crate::{
    Database, Result,
    data::{write_database, write_row},
    database::{write_attachment, write_content, write_folder, write_note},
};

/// Pages that don't exist yet, with everything that belongs to them.
#[derive(Debug, Clone, Default)]
pub struct NewPages {
    /// Folders come before those inside them.
    pub folders: Vec<Folder>,
    pub files: Vec<StoredFile>,
    /// Pages come before those inside them.
    pub pages: Vec<NewPage>,
}

#[derive(Debug, Clone)]
pub struct NewPage {
    pub note: NoteSummary,
    pub blocks: Vec<Block>,
    pub kind: NewPageKind,
}

#[derive(Debug, Clone)]
pub enum NewPageKind {
    Text,
    Database(Box<Schema>),
    /// A row of the database that it is in.
    Row(RowValues),
}

impl Database {
    /// Saves all of it or nothing. Gives what is on each page, in their order.
    pub fn add_pages(&mut self, new: &NewPages) -> Result<Vec<PageFacts>> {
        let transaction = self.connection.transaction()?;
        for file in &new.files {
            write_attachment(&transaction, file)?;
        }
        for folder in &new.folders {
            write_folder(&transaction, folder)?;
        }
        for page in &new.pages {
            write_note(&transaction, &page.note)?;
        }
        // Links and relations can lead to any page, so all of them come first.
        for page in &new.pages {
            if let NewPageKind::Database(schema) = &page.kind {
                write_database(&transaction, page.note.id, schema)?;
            }
        }
        let mut facts = Vec::with_capacity(new.pages.len());
        for NewPage { note, blocks, kind } in &new.pages {
            if let (NewPageKind::Row(values), Some(database)) = (kind, note.parent) {
                write_row(&transaction, database, note.id, values)?;
            }
            let found = write_content(&transaction, &self.keys, note.id, &note.title, blocks)?;
            facts.push(found);
        }
        transaction.commit()?;
        Ok(facts)
    }
}

#[cfg(test)]
mod tests {
    use tars_core::{BlockKind, FolderId, Mention, PageLink, RichText, Style};
    use tars_data::{Layout, PropertyType, Value};

    use super::*;

    fn note(title: &str, parent: Option<&NoteSummary>) -> NoteSummary {
        NoteSummary {
            title: title.into(),
            parent: parent.map(|parent| parent.id),
            ..NoteSummary::new(None)
        }
    }

    fn page(note: NoteSummary, blocks: Vec<Block>, kind: NewPageKind) -> NewPage {
        NewPage { note, blocks, kind }
    }

    #[test]
    fn imported_pages_are_saved_together_or_not_at_all() {
        let mut database = Database::in_memory();
        let folder = |name: &str, parent| Folder {
            id: FolderId::new(),
            parent,
            name: name.into(),
            position: 0,
            sort: None,
            rules: None,
        };
        let top = folder("Import", None);
        let inner = folder("Inner", Some(top.id));
        let mut schema = Schema::new(Layout::Table);
        let number = schema.add_property(PropertyType::Number);
        let table = NoteSummary {
            folder: Some(inner.id),
            ..note("Tasks", None)
        };
        let row = note("Pay", Some(&table));
        let last = note("Last", None);
        // The first page links to the last one.
        let mention = Mention::Page {
            link: PageLink::page(last.id),
            title: "Last".into(),
        };
        let link = Block::paragraph(RichText::mention(mention, &Style::default()));
        let values = RowValues {
            number: 7,
            is_template: false,
            position: 1.,
            cells: [(number, Value::Number(2.5))].into(),
        };
        let mut new = NewPages {
            folders: vec![top, inner],
            files: Vec::new(),
            pages: vec![
                page(note("First", None), vec![link], NewPageKind::Text),
                page(
                    table.clone(),
                    Vec::new(),
                    NewPageKind::Database(schema.clone().into()),
                ),
                page(row.clone(), Vec::new(), NewPageKind::Row(values.clone())),
                page(
                    last.clone(),
                    vec![Block::paragraph("end")],
                    NewPageKind::Text,
                ),
            ],
        };
        let facts = database.add_pages(&new).unwrap();
        assert_eq!(facts[0].links[0].to, Some(PageLink::page(last.id)));
        let library = database.library().unwrap();
        assert_eq!((library.folders.len(), library.notes.len()), (2, 4));
        assert_eq!(library.links.len(), 1);
        assert_eq!(library.databases[0].schema, schema);
        assert_eq!(library.databases[0].next_number, 8);
        assert_eq!(*database.rows(table.id).unwrap()[&row.id], values);
        let blocks = database.blocks(last.id).unwrap();
        assert!(matches!(blocks[0].kind, BlockKind::Text { .. }));

        // A row whose database is missing stops everything.
        new.pages = vec![
            page(note("Never", None), Vec::new(), NewPageKind::Text),
            page(
                note("Lost", Some(&last)),
                Vec::new(),
                NewPageKind::Row(values),
            ),
        ];
        new.folders = vec![folder("Never", None)];
        assert!(database.add_pages(&new).is_err());
        assert_eq!(database.library().unwrap(), library);
    }
}
