use std::sync::{Arc, Mutex};

use cirroport_core::{Browser, Directory, Drive, Entry, ItemKind, ListError, Listing, Page};

use cirroport_core::{SortColumn, SortOrder};
#[tokio::test]
async fn sort_resets_the_cursor_and_preview_has_an_independent_request() {
    let drive = Fake::new("sorted");
    let mut browser = Browser::default();
    let root = browser.select(Some(drive.clone())).unwrap();
    assert!(browser.finish(root.execute().await));
    let old = browser.more().unwrap().execute().await;
    let order = SortOrder {
        column: SortColumn::Modified,
        descending: true,
    };
    let sorted = browser.reorder(order).unwrap().execute().await;
    assert!(!browser.finish(old));
    assert!(browser.finish(sorted));
    let mut preview = browser.fork();
    let child = preview.open(Some("/child".into())).unwrap().execute().await;
    assert!(!browser.finish(child));
    let next = browser.more().unwrap().execute().await;
    assert!(browser.finish(next));
    let requests = drive.requests.lock().unwrap();
    assert_eq!(requests[2].cursor, None);
    assert_eq!(requests[2].sort, Some(order));
    assert_eq!(requests[3].folder.as_deref(), Some("/child"));
    assert_eq!(requests[3].sort, Some(order));
    assert_eq!(requests[4].sort, Some(order));
    assert_eq!(requests[4].folder, None);
    assert_eq!(requests[4].cursor.as_deref(), Some("opaque-token"));
}

struct Fake {
    name: &'static str,
    requests: Mutex<Vec<Directory>>,
}

impl Fake {
    fn new(name: &'static str) -> Arc<Self> {
        Arc::new(Self {
            name,
            requests: Mutex::default(),
        })
    }
}

impl Drive for Fake {
    fn provider_name(&self) -> &'static str {
        self.name
    }

    fn list(&self, directory: Directory) -> Listing<'_> {
        let mut requests = self.requests.lock().unwrap();
        let attempt = requests.len();
        requests.push(directory.clone());
        Box::pin(async move {
            if directory.cursor.is_some() && attempt == 1 {
                return Err(ListError::Unavailable);
            }
            Ok(Page {
                entries: vec![Entry {
                    modified: None,
                    id: attempt.to_string(),
                    name: self.name.into(),
                    kind: ItemKind::File { bytes: 42 },
                }],
                next: directory.cursor.is_none().then(|| "opaque-token".into()),
            })
        })
    }
}

#[tokio::test]
async fn paging_retries_the_same_cursor_without_losing_rows() {
    let drive = Fake::new("one");
    let mut browser = Browser::default();
    assert!(browser.open(None).is_none());
    let first = browser.select(Some(drive.clone())).unwrap();
    assert!(browser.loading());
    assert!(browser.more().is_none());
    assert!(browser.finish(first.execute().await));
    assert!(browser.has_more());

    let second = browser.more().unwrap();
    assert!(browser.more().is_none());
    assert!(browser.finish(second.execute().await));
    assert_eq!(browser.error(), Some(ListError::Unavailable));
    assert_eq!(browser.entries().len(), 1);

    let retry = browser.more().unwrap();
    assert!(browser.error().is_none());
    assert!(browser.finish(retry.execute().await));
    assert_eq!(browser.entries().len(), 2);
    assert!(!browser.has_more());
    let requests = drive.requests.lock().unwrap();
    assert_eq!(requests[0], Directory::default());
    assert_eq!(requests[1].cursor.as_deref(), Some("opaque-token"));
    assert_eq!(requests[1], requests[2]);
}

#[tokio::test]
async fn switching_accounts_rejects_results_from_the_old_client() {
    let mut browser = Browser::default();
    let old = browser.select(Some(Fake::new("A"))).unwrap();
    let current = browser.select(Some(Fake::new("B"))).unwrap();
    assert!(!browser.finish(old.execute().await));
    assert!(browser.loading());
    assert!(browser.entries().is_empty());
    assert!(browser.finish(current.execute().await));
    assert_eq!(browser.entries()[0].name, "B");

    let late = browser.more().unwrap();
    assert!(browser.select(None).is_none());
    assert!(!browser.finish(late.execute().await));
    assert!(!browser.loading());
    assert!(browser.entries().is_empty());
    assert!(browser.provider_name().is_none());
}

#[tokio::test]
async fn navigation_ignores_an_old_result_even_when_reopening_the_same_location() {
    let mut browser = Browser::default();
    let drive = Fake::new("A");
    let old = browser.select(Some(drive.clone())).unwrap();
    let nested = browser.open(Some("folder-id".into())).unwrap();
    let latest = browser.open(None).unwrap();
    assert!(browser.finish(latest.execute().await));
    assert!(!browser.finish(nested.execute().await));
    assert!(!browser.finish(old.execute().await));
    assert_eq!(browser.entries()[0].id, "0");
    assert_eq!(
        drive.requests.lock().unwrap()[1].folder.as_deref(),
        Some("folder-id")
    );
}

#[test]
fn only_the_current_worker_can_end_loading_on_failure() {
    let mut browser = Browser::default();
    let old = browser.select(Some(Fake::new("first"))).unwrap();
    let current = browser.open(None).unwrap();
    assert!(!browser.finish(old.unavailable()));
    assert!(browser.loading());
    assert!(browser.finish(current.unavailable()));
    assert!(!browser.loading());
    assert_eq!(browser.error(), Some(ListError::Unavailable));
}
