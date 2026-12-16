use super::*;
use std::collections::{HashMap, HashSet};

pub(super) fn component(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', '\0', '\n', '\r'])
}

pub(super) fn valid_folder(s: &str) -> bool {
    s == "/"
        || s.strip_prefix('/')
            .is_some_and(|rest| rest.split('/').all(component))
}

pub(super) fn join(parent: &str, name: &str) -> String {
    format!("{}/{}", parent.trim_end_matches('/'), name)
}

fn selected_paths(parent: &str, entries: &[Entry]) -> Option<HashMap<String, u64>> {
    if !valid_folder(parent) || entries.is_empty() {
        return None;
    }
    let mut by_path = HashMap::new();
    let mut ids = HashSet::new();
    for e in entries {
        let id = e.id.parse::<u64>().ok()?;
        let path = join(parent, &e.name);
        if id == 0
            || !ids.insert(id)
            || !component(&e.name)
            || matches!(&e.kind, ItemKind::Folder { locator } if locator != &path)
            || by_path.insert(path, id).is_some()
        {
            return None;
        }
    }
    Some(by_path)
}

impl BaiduDrive {
    pub async fn delete_selection(
        &self,
        parent: &str,
        entries: &[Entry],
    ) -> Result<(), &'static str> {
        const CHANGED: &str = "所选文件已变化，请刷新后重新选择";
        const UNKNOWN: &str = "删除结果未确认，请刷新网盘核对";
        let mut expected = selected_paths(parent, entries).ok_or(CHANGED)?;
        if self.session_matches_owner().await != Some(true) {
            return Err("无法确认百度账号，请重新登录");
        }
        // Filemanager takes paths, not IDs. Match the current parent listing to the
        // exact selection before submitting. Never delete a replacement by name alone.
        let mut paths = vec![];
        for page in 1..=100 {
            let listing = self
                .client
                .get_file_list(parent, page, 1000)
                .await
                .map_err(|_| "无法核对文件，未提交删除")?;
            let count = listing.list.len();
            for item in listing.list {
                if let Some(id) = expected.remove(&item.path) {
                    if id != item.fs_id {
                        return Err(CHANGED);
                    }
                    paths.push(item.path);
                }
            }
            if expected.is_empty() || count < 1000 {
                break;
            }
        }
        if !expected.is_empty() {
            return Err(CHANGED);
        }
        let response = self
            .client
            .delete_selected(&paths)
            .await
            .map_err(|_| UNKNOWN)?;
        if response.success && response.deleted_count == paths.len() {
            Ok(())
        } else {
            Err(match response.errno {
                Some(132) => "请在百度网盘完成安全验证后重试",
                Some(-6) => "账号登录已失效，请重新登录",
                Some(12) => "部分项目可能未删除，请刷新核对",
                _ => UNKNOWN,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deletion_requires_unique_ids_and_direct_children() {
        let mut file = Entry {
            id: "52".into(),
            name: "a".into(),
            modified: None,
            kind: ItemKind::File { bytes: 9 },
        };
        let one = std::slice::from_ref(&file);
        assert_eq!(selected_paths("/", one).unwrap()["/a"], 52);
        assert_eq!(selected_paths("/资料", one).unwrap()["/资料/a"], 52);
        assert!(selected_paths("/", &[]).is_none());
        assert!(selected_paths("/", &[file.clone(), file.clone()]).is_none());
        for parent in ["", "..", "/a/..", "//foo", "a"] {
            assert!(selected_paths(parent, one).is_none());
        }
        for name in ["", ".", "..", "/a", "b/c", "d\\b", "bad\0name"] {
            file.name = name.into();
            assert!(selected_paths("/", std::slice::from_ref(&file)).is_none());
        }
        file.name = "a".into();
        file.kind = ItemKind::Folder {
            locator: "/different".into(),
        };
        assert!(selected_paths("/", &[file]).is_none());
    }
}
