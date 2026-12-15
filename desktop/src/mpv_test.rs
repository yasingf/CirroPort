//! Opt-in verification using an installed mpv.net and a local, silent MP4.
//! This test never needs a cloud account or a public network connection.
use super::*;
use crate::players;
use serde_json::{json, Value};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient},
    time::sleep,
};

async fn request(pipe: &mut BufReader<NamedPipeClient>, cmd: Value) -> Value {
    let msg = json!({"command":cmd, "request_id":1}).to_string() + "\n";
    pipe.get_mut().write_all(msg.as_bytes()).await.unwrap();
    loop {
        let mut line = String::new();
        assert_ne!(pipe.read_line(&mut line).await.unwrap(), 0, "player exited");
        let response: Value = serde_json::from_str(&line).unwrap();
        if response["request_id"] == 1 {
            return response["data"].clone();
        }
    }
}

async fn property(pipe: &mut BufReader<NamedPipeClient>, name: &str) -> Value {
    request(pipe, json!(["get_property", name])).await
}

#[tokio::test]
#[ignore = "requires mpv.net and CIRROPORT_TEST_MP4 pointing to a silent MP4 over 95 s"]
async fn installed_player_streams_and_seeks() {
    let data = std::fs::read(std::env::var_os("CIRROPORT_TEST_MP4").unwrap()).unwrap();
    let len = data.len() as u64;
    let session = Session::bind(Source::Fixture(data), len, "mp4")
        .await
        .unwrap();
    let host = session.video.host.clone();
    let url = session.url();
    let serving = tokio::spawn(session.serve());
    let programs = players::installed();
    let player = programs.first().expect("no installed player");
    eprintln!("Detected first choice: {}", player.display());
    assert!(player.file_name().is_some_and(
        |n| n.eq_ignore_ascii_case("mpvnet.exe") || n.eq_ignore_ascii_case("mpv.net.exe")
    ));
    let pipe_id = format!("cirroport-{:016x}", rand::random::<u64>());
    let config = tempfile::tempdir().unwrap();
    let mut child = players::command(player, &url)
        .unwrap()
        .arg(format!("--input-ipc-server={pipe_id}"))
        .arg(format!("--config-dir={}", config.path().display()))
        .args(["--audio=no", "--save-position-on-quit=no"])
        .spawn()
        .unwrap();
    let outcome = timeout(Duration::from_secs(55), async {
        let pipe = loop {
            if let Ok(pipe) = ClientOptions::new().open(format!(r"\\.\pipe\{pipe_id}")) {
                break pipe;
            }
            if let Some(status) = child.try_wait().unwrap() {
                panic!("mpv.net exited with {status}");
            }
            sleep(Duration::from_millis(120)).await;
        };
        let mut pipe = BufReader::new(pipe);
        let ok = check_playback(&mut pipe, &url).await;
        // Keep mpv.net running through cancellation: the player must not be
        // holding a duplicate of the loopback listener.
        serving.abort();
        let _ = serving.await;
        let closed = TcpStream::connect(&host).await.is_err();
        let alive = child.try_wait().unwrap().is_none();
        eprintln!("Preview closed, listener stopped={closed}, player still running={alive}");
        let _ = pipe
            .get_mut()
            .write_all(b"{\"command\":[\"quit\"]}\n")
            .await;
        ok && closed && alive
    })
    .await;
    for _ in 0..30 {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    if child.try_wait().unwrap().is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    assert!(outcome.expect("timeout waiting for playback"));
}

async fn position(pipe: &mut BufReader<NamedPipeClient>, target: f64) -> f64 {
    loop {
        let value = property(pipe, "time-pos").await;
        if let Some(current) = value.as_f64().filter(|p| *p >= target) {
            return current;
        }
        sleep(Duration::from_millis(120)).await;
    }
}

async fn check_playback(pipe: &mut BufReader<NamedPipeClient>, url: &str) -> bool {
    let initial = position(pipe, 0.2).await;
    let path_ok = property(pipe, "path").await == url;
    let codec = property(pipe, "video-format").await;
    let width = property(pipe, "width").await;
    let height = property(pipe, "height").await;
    let duration = property(pipe, "duration").await;
    eprintln!("Active URL verified={path_ok}, codec={codec}, {width}x{height}, duration={duration}, playback={initial:.2}");
    let before = position(pipe, initial + 1.).await;
    request(pipe, json!(["seek", 90, "absolute+exact"])).await;
    let after = position(pipe, 89.8).await;
    let end = position(pipe, after + 1.).await;
    eprintln!("Before seek={before:.2}, after seek={after:.2}, continuing={end:.2}");
    path_ok
        && !codec.is_null()
        && width.as_u64().is_some_and(|w| w > 0)
        && before < 89.
        && after < 92.
}
