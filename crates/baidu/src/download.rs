//! Per-session downloads. Expand selected directories one page at a time on Tokio.
use super::BaiduDrive;
use cirroport_core::{Directory, Drive, Entry, ItemKind};
use cirroport_engine::{
    auth::Uid,
    downloader::{
        budget_scheduler::{BudgetScheduler, BudgetSchedulerConfig, RequestedSource, VipType},
        ChunkScheduler, DownloadConflictStrategy as Conflict, DownloadManager, TaskStatus,
    },
    persistence::{
        recovery::scan_session_downloads, DownloadRecoveryInfo, PersistenceManager,
        TaskPersistenceStatus,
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
    journal: Option<PathBuf>,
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

// Never overwrite a new target or adopt an unrelated legacy temporary file.
// A missing or truncated private part is safe to restart from byte zero.
fn safe_restore(info: &DownloadRecoveryInfo) -> bool {
    use cirroport_engine::downloader::engine::build_download_temp_path;
    let path = &info.local_path;
    let temp = build_download_temp_path(path, &info.task_id);
    path.is_absolute()
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(safe_component)
        && !path
            .components()
            .any(|n| n == std::path::Component::ParentDir)
        && path
            .parent()
            .is_some_and(|p| p.is_dir() && p.ancestors().all(|a| safe_target(a, true)))
        && path
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        && safe_target(&temp, false)
        && info.remote_path.starts_with('/')
        && info.fs_id != 0
}

impl BaiduDrive {
    pub fn with_download_store(mut self, root: PathBuf) -> Self {
        self.queue.journal = Some(root.join(self.session().uid.to_string()));
        self
    }

    pub fn has_journal(&self) -> bool {
        self.queue.journal.as_ref().is_some_and(|dir| dir.is_dir())
    }

    pub async fn close_downloads(&self, logout: bool) {
        let _guard = self.queue.submit.lock().await;
        if let Some(manager) = self.downloads() {
            manager.close_session(logout).await;
        }
    }

    pub async fn restore_downloads(&self, mut opts: DownloadOptions, auto: bool) -> Option<Report> {
        let _guard = self.queue.submit.lock().await;
        let dir = self.queue.journal.clone()?;
        let uid = self.session().uid;
        let scan = tokio::task::spawn_blocking(move || scan_session_downloads(&dir, uid))
            .await
            .ok()?
            .ok()?;
        let mut report = Report {
            skipped: scan.invalid_tasks.len(),
            ..Default::default()
        };
        if scan.download_tasks.is_empty() {
            return Some(report);
        }
        // Individual records carry the original destination. Do not create
        // a previously configured, possibly disconnected download directory.
        opts.destination = self.queue.journal.clone()?;
        let manager = self.manager(&opts).await?;
        let mut resume = Vec::new();
        let mut reserved = HashSet::new();
        for recovered in scan.download_tasks.into_iter().rev() {
            let Some(mut info) = DownloadRecoveryInfo::from_recovered(&recovered) else {
                report.skipped += 1;
                continue;
            };
            if !safe_restore(&info) || !reserved.insert(info.local_path.clone()) {
                report.skipped += 1;
                continue;
            }
            let part = cirroport_engine::downloader::engine::build_download_temp_path(
                &info.local_path,
                &info.task_id,
            );
            if !part.metadata().is_ok_and(|m| m.len() == info.file_size) {
                // No trusted part remains. Discard stale progress before any
                // legacy-file migration or resumption is attempted.
                if cirroport_engine::persistence::delete_wal_file(
                    self.queue.journal.as_ref()?,
                    &info.task_id,
                )
                .is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
                {
                    report.failed += 1;
                    continue;
                }
                info.completed_chunks.clear();
                info.partial_progress.clear();
            }
            let active = auto
                && !matches!(
                    recovered.metadata.status,
                    Some(TaskPersistenceStatus::Paused | TaskPersistenceStatus::Failed)
                );
            match manager.restore_task(info).await {
                Ok(id) if active => resume.push(id),
                Ok(_) => (),
                Err(_) => report.failed += 1,
            }
        }
        for (_, success, _) in manager.batch_resume(&resume).await {
            if success {
                report.started += 1;
            } else {
                report.failed += 1;
            }
        }
        Some(report)
    }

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
                let mut engine = DownloadManager::new_for_account(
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
                if let Some(dir) = &self.queue.journal {
                    engine.set_session_persistence(PersistenceManager::for_downloads(
                        dir.clone(),
                        user.uid,
                    )?);
                }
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
    use cirroport_engine::persistence::{metadata, scan_all_metadata};

    fn download_root() -> tempfile::TempDir {
        // On macOS, TMPDIR starts with /var, a symlink to /private/var.
        // Exercise normal restoration without relaxing the ancestor checks.
        tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap()
    }

    #[tokio::test]
    async fn restore_keeps_pauses_failures_and_queued_files_separate() {
        let root = download_root();
        let downloads = root.path().join("journal");
        let dir = downloads.join("42");
        let opts = || DownloadOptions {
            destination: root.path().to_owned(),
            conflict: Conflict::AutoRename,
            concurrent: 1,
            threads: 1,
            retries: 1,
        };
        let open = || {
            BaiduDrive::from_session(crate::UserAuth::new(42, "test".into(), "example".into()))
                .unwrap()
                .with_download_store(downloads.clone())
        };
        let first = open();
        let manager = first.manager(&opts()).await.unwrap();
        let mut ids = Vec::new();
        for i in 1..=5 {
            let file = format!("file{i}");
            let id = manager
                .create_task(i, format!("/{file}"), file, 4096, None)
                .await
                .unwrap();
            ids.push(id);
        }
        // None of these files has acquired a URL or a chunk layout yet.
        manager.batch_pause(&ids[..1]).await;
        metadata::update_metadata(&dir, &ids[1], |m| {
            m.set_status(TaskPersistenceStatus::Failed);
        })
        .unwrap();
        metadata::update_metadata(&dir, &ids[3], |m| {
            m.owner_uid = Some(77);
        })
        .unwrap();
        std::fs::write(root.path().join("file5"), "other content").unwrap();
        first.close_downloads(false).await;
        drop(manager);
        drop(first);
        assert_eq!(scan_all_metadata(&dir).unwrap().len(), 5);
        let second = open();
        let report = second.restore_downloads(opts(), false).await.unwrap();
        assert_eq!((report.started, report.skipped, report.failed), (0, 1, 0));
        let engine = second.downloads().unwrap();
        assert_eq!(engine.get_all_tasks().await.len(), 3);
        assert_eq!(
            engine.get_task(&ids[0]).await.unwrap().status,
            TaskStatus::Paused
        );
        assert_eq!(
            engine.get_task(&ids[1]).await.unwrap().status,
            TaskStatus::Failed
        );
        assert_eq!(
            engine.get_task(&ids[2]).await.unwrap().status,
            TaskStatus::Paused
        );
        assert_eq!(
            std::fs::read_to_string(root.path().join("file5")).unwrap(),
            "other content"
        );
        for i in 0..2 {
            let path = root.path().join(format!("file{}", i + 1));
            assert!(engine.cancel_session_download(&ids[i], &path).await.unwrap());
        }
        let queued = engine
            .create_task_with_dir(6, "/file6".into(), "file6".into(), 4096, root.path(), None)
            .await
            .unwrap();
        assert!(engine
            .cancel_session_download(&queued, &root.path().join("file6"))
            .await
            .unwrap());
        second.close_downloads(false).await;
        drop(engine);
        drop(second);
        let third = open();
        third.restore_downloads(opts(), false).await.unwrap();
        let engine = third.downloads().unwrap();
        assert_eq!(engine.get_all_tasks().await.len(), 1);
        assert!(engine.get_task(&ids[2]).await.is_some());
        third.close_downloads(false).await;
    }

    #[tokio::test]
    async fn cold_queue_recovers_partial_and_complete_chunks_only_with_a_valid_part() {
        use cirroport_engine::downloader::engine::build_download_temp_path;
        let root = download_root();
        let store = root.path().join("downloads");
        let directory = store.join("52");
        let target = root.path().join("part.bin");
        let id = "3c72b448-eecb-4f02-890e-ded0e3e02942";
        let temp = build_download_temp_path(&target, id);
        let pm = &mut PersistenceManager::for_downloads(directory.clone(), 52).unwrap();
        pm.register_download_task(
            id.into(),
            34,
            "/part.bin".into(),
            target,
            4096,
            1024,
            4,
            None,
            None,
            None,
            false,
            None,
            None,
            None,
            None,
            Some(52),
        )
        .unwrap();
        pm.on_chunk_completed(id, 2);
        pm.on_chunk_partial_progress(id, 0, 364);
        metadata::update_metadata(&directory, id, |m| {
            m.set_status(TaskPersistenceStatus::Paused)
        })
        .unwrap();
        pm.shutdown().await;
        for (size, bytes) in [(4096, 1388), (20, 0)] {
            std::fs::write(&temp, vec![0; size]).unwrap();
            let drive =
                BaiduDrive::from_session(crate::UserAuth::new(52, "test".into(), "example".into()))
                    .unwrap()
                    .with_download_store(store.clone());
            let opts = DownloadOptions {
                destination: PathBuf::new(),
                conflict: Conflict::AutoRename,
                concurrent: 1,
                threads: 1,
                retries: 1,
            };
            let report = drive.restore_downloads(opts, true).await.unwrap();
            assert_eq!((report.started, report.failed, report.skipped), (0, 0, 0));
            let task = drive.downloads().unwrap().get_task(id).await.unwrap();
            assert_eq!(task.status, TaskStatus::Paused);
            assert_eq!(task.downloaded_size, bytes);
            drive.close_downloads(false).await;
        }
    }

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
