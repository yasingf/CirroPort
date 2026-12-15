//! Per-session downloads. Expand selected directories one page at a time on Tokio.
use super::BaiduDrive;
use cirroport_core::{Directory, Drive, Entry, ItemKind};
use cirroport_engine::{
    auth::Uid,
    downloader::{
        budget_scheduler::{BudgetScheduler, BudgetSchedulerConfig, RequestedSource, VipType},
        ChunkScheduler, DownloadConflictStrategy as Conflict, DownloadManager, TaskStatus,
    },
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::{Mutex, OnceCell, Semaphore};

#[derive(Default)]
pub(super) struct Queue {
    manager: OnceCell<Arc<DownloadManager>>,
    submit: Mutex<()>,
}

pub struct DownloadOptions {
    pub destination: PathBuf,
    pub conflict: Conflict,
    pub concurrent: usize,
    pub threads: usize,
    pub retries: u32,
}

#[derive(Default)]
pub struct Report {
    pub started: usize,
    pub skipped: usize,
    pub failed: usize,
}

// Cloud names are untrusted. Reject separators on all platforms and Windows
// device names, streams, junctions and trailing-dot aliases on Windows.
fn safe_component(name: &str) -> bool {
    if name.is_empty() || matches!(name, "." | "..") || name.contains(['/', '\\', '\0']) {
        return false;
    }
    #[cfg(windows)]
    {
        if name.ends_with(['.', ' '])
            || name.contains([':', '"', '<', '>', '|', '?', '*'])
            || name.chars().any(char::is_control)
        {
            return false;
        }
        let stem = name
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|p| {
            stem.strip_prefix(p).is_some_and(|s| {
                matches!(
                    s,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        }) {
            return false;
        }
    }
    true
}

fn safe_target(path: &Path, folder: bool) -> bool {
    let meta = match path.symlink_metadata() {
        Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
        Ok(meta) => meta,
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    if folder {
        meta.is_dir()
    } else {
        meta.is_file()
    }
}

impl BaiduDrive {
    pub fn downloads(&self) -> Option<Arc<DownloadManager>> {
        self.queue.manager.get().cloned()
    }

    async fn manager(&self, opts: &DownloadOptions) -> Option<Arc<DownloadManager>> {
        let user = self.client.user_auth();
        let manager = self
            .queue
            .manager
            .get_or_try_init(|| async {
                let budget = BudgetScheduler::new(BudgetSchedulerConfig::default());
                budget
                    .add_account(
                        Uid::new(user.uid),
                        VipType::from_raw(user.vip_type),
                        RequestedSource::Auto,
                        RequestedSource::Auto,
                    )
                    .await;
                let engine = DownloadManager::new_for_account(
                    user.clone(),
                    opts.destination.clone(),
                    opts.threads,
                    opts.concurrent,
                    opts.retries,
                    None,
                    None,
                    budget,
                    Arc::new(Semaphore::new(
                        ChunkScheduler::calculate_decrypt_concurrency(),
                    )),
                )?;
                let manager = Arc::new(engine);
                manager.start_session_queue().await;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(manager)
            })
            .await
            .ok()?;
        manager.update_max_threads(opts.threads);
        manager.update_max_concurrent_tasks(opts.concurrent).await;
        Some(manager.clone())
    }

    pub async fn enqueue(
        &self,
        parent: String,
        entries: Vec<Entry>,
        opts: DownloadOptions,
    ) -> Option<Report> {
        if !opts.destination.is_absolute() || !opts.destination.is_dir() || entries.is_empty() {
            return None;
        }
        let _guard = self.queue.submit.lock().await;
        let engine = self.manager(&opts).await?;
        let mut reserved = HashSet::new();
        for task in engine.get_all_tasks().await {
            if task.status != TaskStatus::Completed {
                reserved.insert(task.local_path);
            }
        }
        let mut report = Report::default();
        let mut visited = HashSet::new();
        let mut stack = vec![(parent, opts.destination, entries, None)];
        while let Some((remote, dir, entries, cursor)) = stack.pop() {
            // Each provider cursor is scoped to one folder. Never re-enqueue a
            // repeated page, even if it arrives with another cursor.
            let mut fresh = false;
            for entry in entries {
                if !visited.insert(entry.id.clone()) {
                    continue;
                }
                fresh = true;
                let target = dir.join(&entry.name);
                let folder = matches!(entry.kind, ItemKind::Folder { .. });
                if !safe_component(&entry.name) || !safe_target(&target, folder) {
                    report.failed += 1;
                    continue;
                }
                let path = format!("{}/{}", remote.trim_end_matches('/'), entry.name);
                let bytes = match entry.kind {
                    ItemKind::Folder { locator } => {
                        if locator != path || std::fs::create_dir_all(&target).is_err() {
                            report.failed += 1;
                            continue;
                        }
                        match self
                            .list(Directory {
                                folder: Some(locator.clone()),
                                ..Default::default()
                            })
                            .await
                        {
                            Ok(page) => stack.push((locator, target, page.entries, page.next)),
                            Err(_) => report.failed += 1,
                        }
                        continue;
                    }
                    ItemKind::File { bytes } => bytes,
                };
                let Ok(id) = entry.id.parse::<u64>() else {
                    report.failed += 1;
                    continue;
                };
                if reserved.contains(&target) {
                    report.skipped += 1;
                    continue;
                }
                match engine
                    .create_task_with_dir(id, path, entry.name, bytes, &dir, Some(opts.conflict))
                    .await
                {
                    Ok(task) if task == "skipped" => report.skipped += 1,
                    Ok(task) => {
                        if let Some(item) = engine.get_task(&task).await {
                            if !reserved.insert(item.local_path) {
                                let _ = engine.delete_task(&task, false).await;
                                report.skipped += 1;
                                continue;
                            }
                        }
                        if engine.start_task(&task).await.is_ok() {
                            report.started += 1;
                        } else {
                            report.failed += 1;
                        }
                    }
                    Err(_) => report.failed += 1,
                }
            }
            if fresh && cursor.is_some() {
                match self
                    .list(Directory {
                        folder: Some(remote.clone()),
                        cursor: cursor.clone(),
                        sort: None,
                    })
                    .await
                {
                    Ok(page) if page.next != cursor => {
                        stack.push((remote, dir, page.entries, page.next))
                    }
                    _ => report.failed += 1,
                }
            }
        }
        Some(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_local_component_per_cloud_name() {
        for bad in ["", ".", "..", "a/b", "..\\escape", "/root", "a\0b"] {
            assert!(!safe_component(bad));
        }
        #[cfg(windows)]
        for bad in ["C:escape", "NUL.txt", "COM1", "foo:secret", "folder."] {
            assert!(!safe_component(bad));
        }
        assert!(safe_component("项目资料 2026.zip"));
    }
}
