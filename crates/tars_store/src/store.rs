use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
    thread,
};

use futures_channel::oneshot;

use crate::{Database, Files, Result, StoreError};

type Job = Box<dyn FnOnce(&mut Database) + Send>;

/// Handle to the database, which lives on its own thread.
///
/// Jobs run one at a time in the order they are sent, so a read always sees
/// every write sent before it. Clones share the same database.
#[derive(Clone)]
pub struct Store {
    jobs: Sender<Job>,
    folder: Arc<Path>,
}

impl Store {
    /// Opens the database in `folder` and waits until it is ready.
    pub fn open(folder: PathBuf) -> Result<Self> {
        let (jobs, queue) = mpsc::channel::<Job>();
        let data_folder = Arc::from(folder.as_path());
        let (ready, opened) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("tars-store".into())
            .spawn(move || {
                let mut database = match Database::open(&folder) {
                    Ok(database) => {
                        if ready.send(Ok(())).is_err() {
                            return;
                        }
                        database
                    }
                    Err(error) => {
                        if ready.send(Err(error)).is_err() {
                            tracing::error!(
                                "the database failed to open after startup was cancelled"
                            );
                        }
                        return;
                    }
                };
                for job in queue {
                    job(&mut database);
                }
            })
            .map_err(StoreError::Thread)?;
        opened.recv().map_err(|_| StoreError::Stopped)??;
        Ok(Self {
            jobs,
            folder: data_folder,
        })
    }

    /// The folder with the database and everything that belongs to it.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The pictures and other files of the notes.
    pub fn files(&self) -> Files {
        Files::new(&self.folder)
    }

    /// Queues `job`. It runs even if the returned future is dropped.
    pub fn run<R, F>(&self, job: F) -> impl Future<Output = Result<R>> + Send + use<R, F>
    where
        R: Send + 'static,
        F: FnOnce(&mut Database) -> Result<R> + Send + 'static,
    {
        let (reply, result) = oneshot::channel();
        let sent = self.jobs.send(Box::new(move |database| {
            // The caller may no longer want the result, which is fine.
            drop(reply.send(job(database)));
        }));
        async move {
            sent.map_err(|_| StoreError::Stopped)?;
            result.await.map_err(|_| StoreError::Stopped)?
        }
    }

    /// Runs `job` and blocks until it finishes. Use only at startup and exit.
    pub fn run_blocking<R: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Database) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        let (reply, result) = mpsc::sync_channel(1);
        self.jobs
            .send(Box::new(move |database| {
                drop(reply.send(job(database)));
            }))
            .map_err(|_| StoreError::Stopped)?;
        result.recv().map_err(|_| StoreError::Stopped)?
    }

    /// Blocks until everything queued so far has been saved.
    pub fn finish(&self) -> Result<()> {
        self.run_blocking(|_| Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use tars_core::{Block, NoteSummary};

    use super::*;

    #[test]
    fn a_save_finishes_even_when_nobody_waits_for_it() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path().to_owned()).unwrap();
        let note = NoteSummary::new(None);
        let id = note.id;
        drop(store.run(move |database| database.save_note(&note, &[Block::paragraph("hi")])));
        store.finish().unwrap();
        let blocks = store
            .run_blocking(move |database| database.blocks(id))
            .unwrap();
        assert_eq!(blocks.len(), 1);
    }

    #[test]
    fn a_folder_that_cannot_be_created_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("file");
        std::fs::write(&file, "").unwrap();
        assert!(Store::open(file.join("inside")).is_err());
    }
}
