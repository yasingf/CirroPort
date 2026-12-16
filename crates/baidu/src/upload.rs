//! The plan is fixed before confirmation. Never walk new children after approval.
use super::{
    files::{component, join, valid_folder},
    BaiduDrive,
};
use cirroport_engine::{
    auth::Uid,
    config::UploadConfig,
    downloader::budget_scheduler::{
        BudgetScheduler, BudgetSchedulerConfig, RequestedSource, VipType,
    },
    persistence::{recovery::scan_session_uploads, TaskPersistenceStatus, UploadRecoveryInfo},
    uploader::{UploadConflictStrategy, UploadManager},
};
use std::{collections::HashSet, fs, path::PathBuf, sync::Arc, time::SystemTime};

pub struct UploadOptions {
    pub config_dir: PathBuf,
    pub threads: usize,
    pub concurrent: usize,
    pub retries: u32,
    pub rapid: bool,
    pub conflict: UploadConflictStrategy,
}

struct Source {
    local: PathBuf,
    relative: String,
    bytes: u64,
    modified: Option<SystemTime>,
}

#[derive(Default)]
pub struct UploadPlan {
    dirs: Vec<String>,
    files: Vec<Source>,
    seen: HashSet<String>,
    pub bytes: u64,
    pub skipped: usize,
}

fn regular(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        } // reparse point
    }
    meta.is_dir() || meta.is_file()
}

impl UploadPlan {
    pub fn valid_target(parent: &str) -> bool {
        valid_folder(parent)
            || (parent != "//" && parent.strip_suffix('/').is_some_and(valid_folder))
    }
    pub fn scan(paths: Vec<PathBuf>) -> Result<Self, &'static str> {
        let mut out = Self::default();
        for path in paths {
            if !path.is_absolute() {
                return Err("请选择完整路径");
            }
            out.visit(path, "", 0)?;
        }
        if out.files.is_empty() && out.dirs.is_empty() {
            return Err("没有可上传的文件");
        }
        out.seen = HashSet::new();
        Ok(out)
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.dirs.is_empty()
    }
    pub fn directories(&self) -> usize {
        self.dirs.len()
    }

    fn visit(&mut self, path: PathBuf, parent: &str, depth: usize) -> Result<(), &'static str> {
        const READ: &str = "无法读取所选文件，请检查权限";
        if depth > 96 || self.seen.len() >= 10000 {
            return Err("目录层级过深或超过一万项，请分批上传");
        }
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .filter(|s| component(s))
            .ok_or("文件名无效，无法上传")?;
        let meta = fs::symlink_metadata(&path).map_err(|_| READ)?;
        #[cfg(windows)]
        let hidden = {
            use std::os::windows::fs::MetadataExt;
            meta.file_attributes() & 6 != 0
        };
        #[cfg(not(windows))]
        let hidden = false;
        let private = if meta.is_dir() {
            name.eq_ignore_ascii_case("CirroPort-Signing")
                || ((name.eq_ignore_ascii_case("Data") || name.eq_ignore_ascii_case("CirroPort"))
                    && path.join("desktop.lock").exists())
        } else {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dpapi"))
        };
        if private || !regular(&meta) || (depth > 0 && (hidden || name.starts_with('.'))) {
            self.skipped += 1;
            return Ok(());
        }
        let relative = join(parent, name);
        if !self.seen.insert(relative.clone()) {
            return Err("所选项目重名，请分开上传");
        }
        if meta.is_dir() {
            self.dirs.push(relative.clone());
            for item in fs::read_dir(&path).map_err(|_| READ)? {
                self.visit(item.map_err(|_| READ)?.path(), &relative, depth + 1)?;
            }
        } else {
            self.bytes = self.bytes.saturating_add(meta.len());
            self.files.push(Source {
                local: path,
                relative,
                bytes: meta.len(),
                modified: meta.modified().ok(),
            });
        }
        Ok(())
    }

    fn unchanged(&self) -> bool {
        self.files.iter().all(|file| {
            fs::symlink_metadata(&file.local).is_ok_and(|m| {
                regular(&m)
                    && m.is_file()
                    && m.len() == file.bytes
                    && m.modified().ok() == file.modified
            })
        })
    }
}

impl BaiduDrive {
    pub fn uploads(&self) -> Option<Arc<UploadManager>> {
        self.uploads.get().cloned()
    }

    async fn prepare_uploads(
        &self,
        opts: &UploadOptions,
    ) -> Result<Arc<UploadManager>, &'static str> {
        let user = self.session();
        let manager = self
            .uploads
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
                let config = UploadConfig {
                    max_global_threads: opts.threads,
                    max_concurrent_tasks: opts.concurrent,
                    max_retries: opts.retries,
                    skip_rapid_upload: !opts.rapid,
                    ..Default::default()
                };
                UploadManager::for_session(
                    (*self.client).clone(),
                    user,
                    &config,
                    budget,
                    &opts.config_dir.join(user.uid.to_string()),
                )
            })
            .await
            .map_err(|_| "无法写入上传记录，请检查目录权限")?;
        manager.update_max_threads(opts.threads);
        manager.update_max_concurrent_tasks(opts.concurrent).await;
        manager.update_max_retries(opts.retries);
        Ok(manager.clone())
    }

    pub async fn restore_uploads(
        &self,
        opts: UploadOptions,
        verified: bool,
    ) -> Result<super::Report, &'static str> {
        let uid = self.session().uid;
        let path = opts.config_dir.join(uid.to_string()).join("queue");
        let mut report = super::Report::default();
        if !path.is_dir() {
            return Ok(report);
        }
        let scan = tokio::task::spawn_blocking(move || scan_session_uploads(&path, uid))
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or("无法读取上传记录")?;
        report.skipped = scan.invalid_tasks.len();
        if scan.upload_tasks.is_empty() {
            return Ok(report);
        }
        let manager = self.prepare_uploads(&opts).await?;
        for record in scan.upload_tasks.into_iter().rev() {
            let active = verified
                && matches!(
                    record.metadata.status,
                    Some(TaskPersistenceStatus::Pending | TaskPersistenceStatus::Uploading)
                );
            let Some(info) = UploadRecoveryInfo::from_recovered(&record) else {
                report.skipped += 1;
                continue;
            };
            if info.target_path == "/"
                || !valid_folder(&info.target_path)
                || info
                    .source_path
                    .components()
                    .any(|part| part == std::path::Component::ParentDir)
                || info
                    .upload_id
                    .as_deref()
                    .is_some_and(|s| s.is_empty() || s.len() > 2048 || s.contains(['\r', '\n']))
                || manager.has_task_in_memory(&info.task_id)
            {
                report.skipped += 1;
                continue;
            }
            match manager.restore_task(info).await {
                Ok(id) if active => {
                    if manager.resume_task(&id).await.is_ok() {
                        report.started += 1;
                    } else {
                        report.failed += 1;
                    }
                }
                Ok(_) => (),
                Err(_) => report.skipped += 1,
            }
        }
        Ok(report)
    }

    pub async fn enqueue_uploads(
        &self,
        parent: String,
        plan: UploadPlan,
        opts: UploadOptions,
    ) -> Result<(usize, usize), &'static str> {
        if !UploadPlan::valid_target(&parent) || plan.is_empty() {
            return Err("请使用以 / 开头的网盘目录");
        }
        let parent = if parent == "/" {
            "/"
        } else {
            parent.strip_suffix('/').unwrap_or(&parent)
        };
        let plan = tokio::task::spawn_blocking(move || plan.unchanged().then_some(plan))
            .await
            .ok()
            .flatten()
            .ok_or("文件已变化，请重新选择")?;
        if self.session_matches_owner().await != Some(true) {
            return Err("无法确认百度账号，请重新登录");
        }
        self.client
            .get_file_list(parent, 1, 1)
            .await
            .map_err(|_| "目标目录不可用，请先在网盘中创建")?;
        for dir in &plan.dirs {
            let path = format!("{}{dir}", parent.trim_end_matches('/'));
            if self.client.create_folder(&path).await.is_err() {
                let exists = self
                    .client
                    .filemetas(std::slice::from_ref(&path))
                    .await
                    .is_ok_and(|m| m.list.iter().any(|i| i.path == path && i.isdir == 1));
                if !exists {
                    return Err("创建云端子目录失败，请检查网盘目录");
                }
            }
        }
        if plan.files.is_empty() {
            return Ok((0, 0));
        }
        let manager = self.prepare_uploads(&opts).await?;
        let mut accepted = 0;
        let mut failed = 0;
        for source in plan.files {
            let remote = format!("{}{}", parent.trim_end_matches('/'), source.relative);
            let result = manager
                .create_task_with_owner(
                    source.local,
                    remote,
                    false,
                    false,
                    Some(opts.conflict),
                    Some(!opts.rapid),
                    Uid::new(self.session().uid),
                )
                .await;
            let Ok(id) = result else {
                failed += 1;
                continue;
            };
            if id == "skipped" {
                continue;
            }
            if manager.start_task(&id).await.is_err() {
                failed += 1;
                if manager.get_task(&id).await.is_some_and(|t| {
                    t.status == cirroport_engine::uploader::UploadTaskStatus::Pending
                }) {
                    let _ = manager.cancel_task(&id).await;
                }
            } else {
                accepted += 1;
            }
        }
        Ok((accepted, failed))
    }

    pub async fn close_uploads(&self, logout: bool) {
        if let Some(manager) = self.uploads() {
            manager.close_session(logout).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cirroport_engine::uploader::UploadTaskStatus;
    use std::path::Path;

    fn offline(uid: u64) -> BaiduDrive {
        let user = super::super::UserAuth::new(uid, "fixture".into(), "offline".into());
        BaiduDrive::from_session(user).unwrap()
    }

    fn options(root: &Path) -> UploadOptions {
        UploadOptions {
            config_dir: root.join("accounts"),
            threads: 2,
            concurrent: 1,
            retries: 1,
            rapid: false,
            conflict: UploadConflictStrategy::SmartDedup,
        }
    }

    const CHUNK: u64 = 4 * 1024 * 1024;
    const MD5: &str = "b5cfa9d6c8febd618f91ac2843d50a1d";

    async fn fixture(root: &Path) -> (BaiduDrive, Arc<UploadManager>, String) {
        let drive = offline(1001);
        let path = root.join("source.bin");
        fs::File::create(&path)
            .unwrap()
            .set_len(CHUNK * 2 + 43)
            .unwrap();
        let manager = drive.prepare_uploads(&options(root)).await.unwrap();
        let id = manager
            .create_task_with_owner(
                path,
                "/资料/source.bin".into(),
                false,
                false,
                Some(UploadConflictStrategy::AutoRename),
                Some(false),
                Uid::new(1001),
            )
            .await
            .unwrap();
        (drive, manager, id)
    }

    #[tokio::test]
    async fn upload_recovers_session_chunks_and_pending_merge_across_restarts() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (drive, manager, id) = fixture(root).await;
        let journal = manager.persistence_manager().await.unwrap();
        {
            let pm = journal.lock().await;
            pm.update_upload_id(&id, "test-session".into()).unwrap();
            pm.on_chunk_completed_with_md5(&id, 0, MD5.into());
        }
        drive.close_uploads(false).await;
        drop((journal, manager, drive));
        let dir = root.join("accounts/1001/queue");
        assert!(scan_session_uploads(&dir, 1002)
            .unwrap()
            .upload_tasks
            .is_empty());
        let read = || {
            let recovered = scan_session_uploads(&dir, 1001).unwrap();
            UploadRecoveryInfo::from_recovered(&recovered.upload_tasks[0]).unwrap()
        };
        let first = read();
        assert_eq!(first.uploaded_bytes(), CHUNK);
        assert_eq!(first.pending_chunks(), vec![1, 2]);
        assert_eq!(first.upload_id.as_deref(), Some("test-session"));
        let reopened = offline(1001);
        let report = reopened
            .restore_uploads(options(root), false)
            .await
            .unwrap();
        assert_eq!(report.started + report.skipped + report.failed, 0);
        let manager = reopened.uploads().unwrap();
        let t = manager.get_task(&id).await.unwrap();
        assert_eq!(t.status, UploadTaskStatus::Paused);
        assert_eq!(t.uploaded_size, CHUNK);
        assert_eq!(t.owner_uid.raw(), 1001);
        assert_eq!(t.conflict_strategy, UploadConflictStrategy::AutoRename);
        assert_eq!(t.skip_rapid_upload, Some(false));
        let journal = manager.persistence_manager().await.unwrap();
        {
            let pm = journal.lock().await;
            assert_eq!(pm.get_chunk_md5s(&id).unwrap()[0].as_deref(), Some(MD5));
            pm.on_chunk_completed_with_md5(&id, 2, MD5.into());
        }
        reopened.close_uploads(false).await;
        let second = read();
        assert_eq!(second.pending_chunks(), vec![1]);
        assert_eq!(second.uploaded_bytes(), CHUNK + 43);
        let third = offline(1001);
        assert_eq!(
            third
                .restore_uploads(options(root), true)
                .await
                .unwrap()
                .started,
            1
        );
        let m = third.uploads().unwrap();
        assert_eq!(
            m.get_task(&id).await.unwrap().status,
            UploadTaskStatus::Pending
        );
        m.pause_task(&id, true).await.unwrap();
        m.persistence_manager()
            .await
            .unwrap()
            .lock()
            .await
            .on_chunk_completed_with_md5(&id, 1, MD5.into());
        third.close_uploads(false).await;
        let all = read();
        assert_eq!(all.uploaded_bytes(), 2 * CHUNK + 43);
        assert!(all.pending_chunks().is_empty());
        let last = offline(1001);
        let report = last.restore_uploads(options(root), true).await.unwrap();
        assert_eq!(report.started, 0);
        let m = last.uploads().unwrap();
        assert_eq!(
            m.get_task(&id).await.unwrap().status,
            UploadTaskStatus::Paused
        );
        m.persistence_manager()
            .await
            .unwrap()
            .lock()
            .await
            .on_task_completed(&id)
            .unwrap();
        last.close_uploads(false).await;
        assert!(scan_session_uploads(&dir, 1001)
            .unwrap()
            .upload_tasks
            .is_empty());
    }

    #[tokio::test]
    async fn logout_pauses_pending_and_replaced_sources_are_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (drive, _, id) = fixture(root).await;
        drive.close_uploads(true).await;
        let second = offline(1001);
        let report = second.restore_uploads(options(root), true).await.unwrap();
        assert_eq!(report.started, 0);
        let manager = second.uploads().unwrap();
        assert_eq!(
            manager.get_task(&id).await.unwrap().status,
            UploadTaskStatus::Paused
        );
        let file = fs::OpenOptions::new()
            .write(true)
            .open(root.join("source.bin"))
            .unwrap();
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(100))
            .unwrap();
        drop(file);
        assert!(manager.resume_task(&id).await.is_err());
        second.close_uploads(false).await;
        let third = offline(1001);
        let report = third.restore_uploads(options(root), true).await.unwrap();
        assert_eq!((report.started, report.skipped), (0, 1));
        third.close_uploads(false).await;
        fs::remove_file(root.join("source.bin")).unwrap();
        let fourth = offline(1001);
        assert_eq!(
            fourth
                .restore_uploads(options(root), true)
                .await
                .unwrap()
                .skipped,
            1
        );
        fourth.close_uploads(false).await;
    }

    #[tokio::test]
    async fn failed_upload_stays_failed_and_invalid_wal_is_ignored() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (drive, manager, id) = fixture(root).await;
        let pm = manager.persistence_manager().await.unwrap();
        pm.lock()
            .await
            .update_task_error(&id, "mock error".into())
            .unwrap();
        drive.close_uploads(false).await;
        let second = offline(1001);
        assert_eq!(
            second
                .restore_uploads(options(root), true)
                .await
                .unwrap()
                .started,
            0
        );
        let manager = second.uploads().unwrap();
        assert_eq!(
            manager.get_task(&id).await.unwrap().status,
            UploadTaskStatus::Failed
        );
        manager
            .persistence_manager()
            .await
            .unwrap()
            .lock()
            .await
            .on_chunk_completed_with_md5(&id, 1, MD5.into());
        second.close_uploads(false).await;
        // No upload ID was persisted. Never attach this progress to a fresh precreate.
        let third = offline(1001);
        let r = third.restore_uploads(options(root), true).await.unwrap();
        assert_eq!((r.started, r.skipped), (0, 1));
        assert!(third.uploads().is_none());
    }

    #[tokio::test]
    async fn queue_is_owned_by_one_account_and_teardown_keeps_source() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("upload-test.txt");
        fs::write(&path, b"local test").unwrap();
        let auth = super::super::UserAuth::new(1001, "sample".into(), "offline".into());
        let drive = BaiduDrive::from_session(auth).unwrap();
        let opts = UploadOptions {
            config_dir: root.path().to_owned(),
            threads: 2,
            concurrent: 1,
            retries: 1,
            rapid: true,
            conflict: UploadConflictStrategy::AutoRename,
        };
        let manager = drive.prepare_uploads(&opts).await.unwrap();
        let pool = manager.task_slot_pool();
        tokio::task::yield_now().await;
        assert!(pool.is_cleanup_task_running().await);
        let id = manager
            .create_task(
                path.clone(),
                "/upload-test.txt".into(),
                false,
                false,
                Some(opts.conflict),
            )
            .await
            .unwrap();
        let task = manager.get_task(&id).await.unwrap();
        assert_eq!(task.owner_uid.raw(), 1001);
        assert_eq!(task.total_size, 10);
        assert_eq!(task.remote_path, "/upload-test.txt");
        assert_eq!(task.conflict_strategy, UploadConflictStrategy::AutoRename);
        drive.close_uploads(false).await;
        assert!(manager.get_all_task_ids().is_empty());
        assert_eq!(fs::read(path).unwrap(), b"local test");
        drop(manager);
        drop(drive);
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while pool.is_cleanup_task_running().await {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }
    #[test]
    fn rejects_ambiguous_destinations() {
        for path in [
            "",
            "relative",
            "//",
            "/a//b",
            "/..",
            "/a/../b",
            "/bad\\name",
        ] {
            assert!(!UploadPlan::valid_target(path));
        }
        for path in ["/", "/资料", "/dir/"] {
            assert!(UploadPlan::valid_target(path));
        }
    }
    #[test]
    fn plan_preserves_hierarchy_and_rejects_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("资料");
        fs::create_dir_all(root.join("项目")).unwrap();
        let f = root.join("项目/一.txt");
        fs::write(&f, b"test").unwrap();
        fs::write(root.join(".private"), b"hidden").unwrap();
        fs::create_dir(root.join("Data")).unwrap();
        fs::write(root.join("Data/desktop.lock"), b"").unwrap();
        fs::write(root.join("Data/settings.json"), b"private").unwrap();
        fs::write(root.join("update-v1.dpapi"), b"private").unwrap();
        let plan = UploadPlan::scan(vec![root.clone()]).unwrap();
        assert_eq!(
            (plan.len(), plan.directories(), plan.skipped, plan.bytes),
            (1, 2, 3, 4)
        );
        assert_eq!(plan.files[0].relative, "/资料/项目/一.txt");
        assert!(plan.unchanged());
        fs::write(&f, b"changed").unwrap();
        assert!(!plan.unchanged());
        assert!(UploadPlan::scan(vec![root.clone(), root]).is_err());
        assert!(UploadPlan::scan(vec![PathBuf::from("relative")]).is_err());
    }
}
