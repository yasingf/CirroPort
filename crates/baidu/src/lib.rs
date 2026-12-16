//! Adapts one authenticated Baidu account.

mod download;
mod files;
mod upload;
pub use upload::{UploadOptions, UploadPlan};
mod share;
pub use download::{DownloadOptions, Report};

use cirroport_core::{
    Directory, Drive, Entry, ItemKind, ListError, Listing, Page, SortColumn, SortOrder,
};
use cirroport_engine::{FileItem, NetdiskClient};
use std::sync::Arc;

pub use cirroport_engine::auth::{CookieLoginAuth, QRCodeAuth, QRCodeStatus, UserAuth};

pub use cirroport_engine::netdisk::client::{QuotaError, RemoteFile};

pub const PROVIDER_NAME: &str = "百度网盘";
const PAGE_SIZE: u32 = 100;

pub struct BaiduDrive {
    client: Arc<NetdiskClient>,
    queue: download::Queue,
    uploads: tokio::sync::OnceCell<Arc<cirroport_engine::uploader::UploadManager>>,
}

impl BaiduDrive {
    pub fn from_session(user: UserAuth) -> Result<Self, ListError> {
        NetdiskClient::new(user)
            .map(Arc::new)
            .map(Self::new)
            .map_err(|_| ListError::Unavailable)
    }

    pub fn session(&self) -> &UserAuth {
        self.client.user_auth()
    }

    pub async fn session_matches_owner(&self) -> Option<bool> {
        self.client.session_matches_owner().await
    }

    pub async fn quota(&self) -> Result<(u64, u64), QuotaError> {
        self.client.get_quota().await
    }

    pub async fn preview(&self, path: &str, size: u64) -> Option<RemoteFile> {
        self.client.open_preview(path, size).await.ok()
    }

    pub async fn create_folder(&self, parent: &str, name: &str) -> Result<(), ListError> {
        if !parent.starts_with('/')
            || name.is_empty()
            || matches!(name, "." | "..")
            || name.contains(['/', '\\', '\0'])
        {
            return Err(ListError::InvalidLocation);
        }
        let path = format!("{}/{}", parent.trim_end_matches('/'), name);
        self.client
            .create_folder(&path)
            .await
            .map(|_| ())
            .map_err(|_| ListError::Unavailable)
    }

    pub fn new(client: Arc<NetdiskClient>) -> Self {
        Self {
            client,
            queue: Default::default(),
            uploads: Default::default(),
        }
    }
}

impl Drive for BaiduDrive {
    fn provider_name(&self) -> &'static str {
        PROVIDER_NAME
    }

    fn list(&self, directory: Directory) -> Listing<'_> {
        Box::pin(async move {
            let (path, page) = location(&directory)?;
            let (order, desc) = sort_parameters(directory.sort.unwrap_or_default());
            let response = self
                .client
                .get_file_list_ordered(path, page, PAGE_SIZE, order, desc)
                .await
                .map_err(|_| ListError::Unavailable)?;
            Ok(map_page(response.list, page))
        })
    }
}

fn sort_parameters(order: SortOrder) -> (&'static str, bool) {
    let field = match order.column {
        SortColumn::Name => "name",
        SortColumn::Size => "size",
        SortColumn::Modified => "time",
    };
    (field, order.descending)
}

fn location(directory: &Directory) -> Result<(&str, u32), ListError> {
    let path = directory.folder.as_deref().unwrap_or("/");
    if !path.starts_with('/') || path.contains('\0') {
        return Err(ListError::InvalidLocation);
    }
    let page = directory
        .cursor
        .as_deref()
        .unwrap_or("1")
        .parse::<u32>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or(ListError::InvalidLocation)?;
    Ok((path, page))
}

fn map_page(items: Vec<FileItem>, page: u32) -> Page {
    // Baidu's list response doesn't have has_more. A full page permits one more probe.
    let next = if items.len() == PAGE_SIZE as usize {
        page.checked_add(1).map(|n| n.to_string())
    } else {
        None
    };
    let entries = items
        .into_iter()
        .map(|item| {
            let kind = if item.is_directory() {
                ItemKind::Folder { locator: item.path }
            } else {
                ItemKind::File { bytes: item.size }
            };
            Entry {
                id: item.fs_id.to_string(),
                name: item.server_filename,
                modified: Some(item.server_mtime),
                kind,
            }
        })
        .collect();
    Page { entries, next }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(isdir: i32) -> FileItem {
        FileItem {
            fs_id: u64::MAX,
            path: "/资料/项目".into(),
            server_filename: "项目".into(),
            size: 1_u64 << 40,
            isdir,
            category: 0,
            md5: None,
            server_ctime: 0,
            server_mtime: 0,
            local_ctime: 0,
            local_mtime: 0,
        }
    }

    #[test]
    fn maps_sort_columns_and_direction_for_every_page() {
        for (column, field) in [
            (SortColumn::Name, "name"),
            (SortColumn::Size, "size"),
            (SortColumn::Modified, "time"),
        ] {
            for descending in [true, false] {
                assert_eq!(
                    sort_parameters(SortOrder { column, descending }),
                    (field, descending)
                );
            }
        }
    }

    #[test]
    fn root_is_one_based_and_invalid_locations_cannot_reach_the_client() {
        assert_eq!(location(&Directory::default()), Ok(("/", 1)));
        let mut dir = Directory {
            folder: Some("/资料".into()),
            cursor: Some("2".into()),
            sort: None,
        };
        assert_eq!(location(&dir), Ok(("/资料", 2)));
        for bad in ["0", "-1", "garbage", "4294967296"] {
            dir.cursor = Some(bad.into());
            assert_eq!(location(&dir), Err(ListError::InvalidLocation));
        }
        dir.cursor = None;
        dir.folder = Some("relative".into());
        assert_eq!(location(&dir), Err(ListError::InvalidLocation));
    }

    #[test]
    fn conversion_preserves_large_ids_sizes_and_folder_paths() {
        let page = map_page(vec![item(1), item(0)], 1);
        assert_eq!(page.entries[0].id, u64::MAX.to_string());
        assert_eq!(
            page.entries[0].kind,
            ItemKind::Folder {
                locator: "/资料/项目".into()
            }
        );
        assert_eq!(page.entries[1].kind, ItemKind::File { bytes: 1_u64 << 40 });
        assert_eq!(page.next, None);
    }

    #[test]
    fn full_page_allows_a_probe_but_empty_page_ends_listing() {
        assert_eq!(
            map_page(vec![item(0); PAGE_SIZE as usize], 4)
                .next
                .as_deref(),
            Some("5")
        );
        assert_eq!(map_page(vec![], 5), Page::default());
    }
}
