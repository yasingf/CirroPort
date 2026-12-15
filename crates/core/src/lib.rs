//! CirroPort's shared file browser. No GUI, transport or credential types live here.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// An identifier belongs to one provider. It may be a path, an opaque ID or a token.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Directory {
    /// None is the provider's root.
    pub folder: Option<String>,
    /// None requests the first page. The UI never calculates page numbers.
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Folder { locator: String },
    File { bytes: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub modified: Option<i64>,
    pub kind: ItemKind,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub entries: Vec<Entry>,
    pub next: Option<String>,
}

/// Only safe failure categories cross into the UI. Network errors can contain signed URLs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListError {
    InvalidLocation,
    Unavailable,
}

pub type Listing<'a> = Pin<Box<dyn Future<Output = Result<Page, ListError>> + Send + 'a>>;

/// Each implementation owns one authenticated account. No global "current" client.
pub trait Drive: Send + Sync {
    fn provider_name(&self) -> &'static str;
    fn list(&self, directory: Directory) -> Listing<'_>;
}

/// A single request captures its account and location before leaving the UI thread.
pub struct Request {
    drive: Arc<dyn Drive>,
    directory: Directory,
    token: Arc<()>,
}

pub struct Response {
    token: Arc<()>,
    result: Result<Page, ListError>,
}

impl Request {
    /// A worker can terminate before returning a page. Keep the same token so that
    /// a cancelled, superseded worker cannot clear the new request's loading state.
    pub fn unavailable(&self) -> Response {
        Response {
            token: self.token.clone(),
            result: Err(ListError::Unavailable),
        }
    }

    pub async fn execute(self) -> Response {
        Response {
            token: self.token,
            result: self.drive.list(self.directory).await,
        }
    }
}

/// A browser belongs to one view. Call finish on the UI thread.
#[derive(Default)]
pub struct Browser {
    drive: Option<Arc<dyn Drive>>,
    folder: Option<String>,
    entries: Vec<Entry>,
    next: Option<String>,
    pending: Option<Arc<()>>,
    error: Option<ListError>,
}

impl Browser {
    pub fn provider_name(&self) -> Option<&'static str> {
        self.drive.as_ref().map(|drive| drive.provider_name())
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }

    pub fn error(&self) -> Option<ListError> {
        self.error
    }

    pub fn has_more(&self) -> bool {
        self.next.is_some() && !self.loading()
    }

    /// Switching accounts also invalidates callbacks queued by the previous account.
    pub fn select(&mut self, drive: Option<Arc<dyn Drive>>) -> Option<Request> {
        self.drive = drive;
        self.open(None)
    }

    pub fn open(&mut self, folder: Option<String>) -> Option<Request> {
        self.pending = None;
        self.folder = folder;
        self.next = None;
        self.entries.clear();
        self.error = None;
        self.request()
    }

    pub fn more(&mut self) -> Option<Request> {
        if self.has_more() {
            self.request()
        } else {
            None
        }
    }

    fn request(&mut self) -> Option<Request> {
        let drive = self.drive.clone()?;
        let token = Arc::new(());
        self.pending = Some(token.clone());
        self.error = None;
        Some(Request {
            drive,
            token,
            directory: Directory {
                folder: self.folder.clone(),
                cursor: self.next.clone(),
            },
        })
    }

    /// Ignore late results even if the user reopened the same path on a different drive.
    pub fn finish(&mut self, response: Response) -> bool {
        if !self
            .pending
            .as_ref()
            .is_some_and(|t| Arc::ptr_eq(t, &response.token))
        {
            return false;
        }
        self.pending = None;
        match response.result {
            Ok(page) => {
                self.entries.extend(page.entries);
                self.next = page.next;
            }
            Err(error) => self.error = Some(error),
        }
        true
    }
}
