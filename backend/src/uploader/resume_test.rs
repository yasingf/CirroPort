//! Exercise real queue scheduling and request bodies against a loopback-only service.
use super::{UploadConflictStrategy, UploadManager, UploadTaskStatus};
use crate::{
    auth::{Uid, UserAuth},
    config::UploadConfig,
    downloader::budget_scheduler::{
        BudgetScheduler, BudgetSchedulerConfig, RequestedSource, VipType,
    },
    persistence::{recovery::scan_session_uploads, UploadRecoveryInfo},
    NetdiskClient,
};
use std::{path::Path, sync::Arc, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const UID: u64 = 1081;
const CHUNK: usize = 4 * 1024 * 1024;

async fn manager(dir: &Path, port: u16) -> Arc<UploadManager> {
    let user = UserAuth::new(UID, "fixture".into(), "offline".into());
    let client = NetdiskClient::new(user.clone())
        .unwrap()
        .with_upload_loopback(port);
    let budget = BudgetScheduler::new(BudgetSchedulerConfig::default());
    budget
        .add_account(
            Uid::new(UID),
            VipType::from_raw(user.vip_type),
            RequestedSource::Auto,
            RequestedSource::Auto,
        )
        .await;
    let config = UploadConfig {
        max_global_threads: 1,
        max_concurrent_tasks: 1,
        ..Default::default()
    };
    UploadManager::for_session(client, &user, &config, budget, dir).unwrap()
}

async fn request(listener: &TcpListener) -> (TcpStream, String, Vec<u8>) {
    let mut peer = BufReader::new(listener.accept().await.unwrap().0);
    let mut path = String::new();
    peer.read_line(&mut path).await.unwrap();
    let mut size = 0usize;
    loop {
        let mut line = String::new();
        assert!(peer.read_line(&mut line).await.unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        if let Some(len) = line.to_lowercase().strip_prefix("content-length:") {
            size = len.trim().parse().unwrap();
        }
    }
    assert!((1..CHUNK + 2048).contains(&size));
    let mut body = vec![0; size];
    peer.read_exact(&mut body).await.unwrap();
    (peer.into_inner(), path, body)
}

async fn reply(mut stream: TcpStream, json: serde_json::Value) {
    let s = json.to_string();
    stream.write_all(format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{s}", s.len()).as_bytes()).await.unwrap();
}

async fn receive_part(listener: &TcpListener, seq: usize, bytes: &[u8]) -> TcpStream {
    let (stream, header, body) = request(listener).await;
    assert!(header.contains("uploadid=fixture-session"), "{header}");
    assert!(header.contains(&format!("partseq={seq} ")), "{header}");
    let start = body.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    assert!(body[start..].starts_with(bytes));
    assert!(body[start + bytes.len()..].starts_with(b"\r\n--"));
    stream
}

#[tokio::test]
async fn desktop_upload_exit_and_cold_resume() {
    tokio::time::timeout(Duration::from_secs(25), round_trip())
        .await
        .unwrap();
}

async fn round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let path = tmp.path().join("fixture.bin");
    let source = (0..2 * CHUNK + 43)
        .map(|i| (i % 251) as u8)
        .collect::<Vec<_>>();
    std::fs::write(&path, &source).unwrap();
    let hashes = source
        .chunks(CHUNK)
        .map(|part| format!("{:x}", md5::compute(part)))
        .collect::<Vec<_>>();
    let first = manager(tmp.path(), port).await;
    let id = first
        .create_task_with_owner(
            path,
            "/fixture.bin".into(),
            false,
            false,
            Some(UploadConflictStrategy::AutoRename),
            Some(false),
            Uid::new(UID),
        )
        .await
        .unwrap();
    first.start_task(&id).await.unwrap();
    let (pre, header, _) = request(&listener).await;
    assert!(header.starts_with("POST /api/precreate "));
    reply(
        pre,
        serde_json::json!({"errno":0,"return_type":1,"uploadid":"fixture-session"}),
    )
    .await;
    let part = receive_part(&listener, 0, &source[..CHUNK]).await;
    reply(part, serde_json::json!({"md5":hashes[0]})).await;
    // The second part was sent but never acknowledged. It must be sent again.
    let interrupted = receive_part(&listener, 1, &source[CHUNK..2 * CHUNK]).await;
    first.close_session(false).await;
    drop(first);
    drop(interrupted);

    let dir = tmp.path().join("queue");
    let scan = scan_session_uploads(&dir, UID).unwrap();
    let info = UploadRecoveryInfo::from_recovered(&scan.upload_tasks[0]).unwrap();
    assert_eq!(info.pending_chunks(), vec![1, 2]);
    let second = manager(tmp.path(), port).await;
    assert_eq!(second.restore_task(info).await.unwrap(), id);
    second.resume_task(&id).await.unwrap();
    for n in [1, 2] {
        let part = receive_part(
            &listener,
            n,
            &source[n * CHUNK..source.len().min((n + 1) * CHUNK)],
        )
        .await;
        reply(part, serde_json::json!({"md5":hashes[n]})).await;
    }
    let (merge, header, body) = request(&listener).await;
    assert!(header.starts_with("POST /api/create "));
    let form = urlencoding::decode(std::str::from_utf8(&body).unwrap()).unwrap();
    assert!(form.contains("rtype=1") && form.contains("uploadid=fixture-session"));
    assert!(form.contains(&serde_json::to_string(&hashes).unwrap()));
    reply(merge, serde_json::json!({"errno":0,"fs_id":45})).await;
    loop {
        let task = second.get_task(&id).await.unwrap();
        if task.status == UploadTaskStatus::Completed {
            break;
        }
        assert_ne!(task.status, UploadTaskStatus::Failed, "{:?}", task.error);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    second.close_session(false).await;
    assert!(scan_session_uploads(&dir, UID)
        .unwrap()
        .upload_tasks
        .is_empty());
}

#[tokio::test]
async fn desktop_upload_rapid_success_clears_session() {
    tokio::time::timeout(Duration::from_secs(12), async {
        let tmp = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let path = tmp.path().join("match.txt");
        std::fs::write(&path, b"test").unwrap();
        let m = manager(tmp.path(), listener.local_addr().unwrap().port()).await;
        let id = m
            .create_task(path, "/match.txt".into(), false, false, None)
            .await
            .unwrap();
        m.start_task(&id).await.unwrap();
        let (pre, header, _) = request(&listener).await;
        assert!(header.starts_with("POST /api/precreate "));
        reply(pre, serde_json::json!({"errno":0,"return_type":2})).await;
        loop {
            let task = m.get_task(&id).await.unwrap();
            if task.status == UploadTaskStatus::RapidUploadSuccess {
                break;
            }
            assert_ne!(task.status, UploadTaskStatus::Failed);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        m.close_session(false).await;
        assert!(scan_session_uploads(&tmp.path().join("queue"), UID)
            .unwrap()
            .upload_tasks
            .is_empty());
    })
    .await
    .unwrap();
}
