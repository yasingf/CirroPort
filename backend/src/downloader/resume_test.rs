//! Cold start with real scheduling, cancellation, file writes and HTTP ranges.
use super::*;
use crate::persistence::{recovery::scan_session_downloads, TaskPersistenceStatus};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::time::{sleep, timeout, Duration};

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn desktop_exit_and_cold_resume() {
    timeout(Duration::from_secs(25), round_trip(false))
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn desktop_cancel_live_download_stops_writes_and_forgets_resume() {
    timeout(Duration::from_secs(25), round_trip(true))
        .await
        .unwrap();
}

async fn round_trip(cancel: bool) {
    let dir = tempfile::tempdir().unwrap();
    let wal = dir.path().join("journal");
    let target = dir.path().join("test.bin");
    let user = super::tests::create_mock_user_auth();
    let owner = user.uid;
    let file = Arc::new(
        (0..4 * 1024 * 1024)
            .map(|i| (i % 251) as u8)
            .collect::<Vec<_>>(),
    );
    let size = file.len() as u64;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let source = file.clone();
    let server = tokio::spawn(async move {
        while let Ok((peer, _)) = listener.accept().await {
            let tx = tx.clone();
            let data = source.clone();
            tokio::spawn(async move {
                let mut peer = BufReader::new(peer);
                let mut requested = None;
                loop {
                    let mut line = String::new();
                    if peer.read_line(&mut line).await.unwrap() == 0 {
                        return;
                    }
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(range) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        let (a, b) = range.trim().split_once('-').unwrap();
                        requested =
                            Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
                    }
                }
                let (start, end) = requested.unwrap();
                tx.send(start as u64).unwrap();
                let head = format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{size}\r\nConnection: close\r\n\r\n", end-start+1);
                let mut peer = peer.into_inner();
                peer.write_all(head.as_bytes()).await.unwrap();
                for part in data[start..=end].chunks(32768) {
                    if peer.write_all(part).await.is_err() {
                        break;
                    }
                    sleep(Duration::from_millis(4)).await;
                }
            });
        }
    });

    let open = || async {
        let mut manager = DownloadManager::new(user.clone(), dir.path().to_owned())
            .await
            .unwrap();
        manager.engine.fixture.set(addr).unwrap();
        manager.set_session_persistence(
            PersistenceManager::for_downloads(wal.clone(), owner).unwrap(),
        );
        let manager = Arc::new(manager);
        manager.start_session_queue().await;
        manager
    };
    let first = open().await;
    // This local fixture has no cloud file ID.
    let id = first
        .create_task(0, "/test.bin".into(), "test.bin".into(), size, None)
        .await
        .unwrap();
    first.start_task(&id).await.unwrap();
    assert_eq!(rx.recv().await, Some(0));
    while first.get_task(&id).await.unwrap().downloaded_size < 256 * 1024 {
        sleep(Duration::from_millis(5)).await;
    }
    if cancel {
        let part = crate::downloader::engine::build_download_temp_path(&target, &id);
        let legacy = crate::downloader::engine::build_legacy_download_temp_path(&target);
        std::fs::write(&target, "original").unwrap();
        std::fs::write(&legacy, "unrelated").unwrap();
        assert!(!first.cancel_session_download(&id, &legacy).await.unwrap());
        assert!(first.cancel_session_download(&id, &target).await.unwrap());
        assert!(first.get_task(&id).await.is_none());
        assert!(!first.cancel_session_download(&id, &target).await.unwrap());
        let stopped = std::fs::read(&part).unwrap();
        sleep(Duration::from_millis(100)).await;
        first.close_session(false).await;
        assert_eq!(std::fs::read(part).unwrap(), stopped);
        assert_eq!(std::fs::read(target).unwrap(), b"original");
        assert_eq!(std::fs::read(legacy).unwrap(), b"unrelated");
        assert!(scan_session_downloads(&wal, owner)
            .unwrap()
            .download_tasks
            .is_empty());
        server.abort();
        return;
    }
    first.close_session(false).await;
    drop(first);
    assert!(!target.exists());
    assert!(scan_session_downloads(&wal, owner + 1)
        .unwrap()
        .download_tasks
        .is_empty());
    let mut saved = scan_session_downloads(&wal, owner).unwrap();
    assert_eq!(saved.download_tasks.len(), 1);
    let record = saved.download_tasks.pop().unwrap();
    assert_ne!(record.metadata.status, Some(TaskPersistenceStatus::Paused));
    let offset = record.partial_progress[&0];
    assert!((1..size).contains(&offset));
    eprintln!("Cold resume range starts at {offset} of {size} bytes");
    let second = open().await;
    second
        .restore_task(DownloadRecoveryInfo::from_recovered(&record).unwrap())
        .await
        .unwrap();
    assert_eq!(second.get_task(&id).await.unwrap().downloaded_size, offset);
    second.resume_task(&id).await.unwrap();
    assert_eq!(rx.recv().await, Some(offset));
    loop {
        let task = second.get_task(&id).await.unwrap();
        if task.status == TaskStatus::Completed {
            break;
        }
        assert_ne!(task.status, TaskStatus::Failed);
        sleep(Duration::from_millis(20)).await;
    }
    assert!(!second.cancel_session_download(&id, &target).await.unwrap());
    second.close_session(false).await;
    assert_eq!(std::fs::read(target).unwrap().as_slice(), file.as_slice());
    assert!(scan_session_downloads(&wal, owner)
        .unwrap()
        .download_tasks
        .is_empty());
    server.abort();
}
