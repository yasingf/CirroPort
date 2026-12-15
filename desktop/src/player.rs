//! One expiring loopback URL per open video. The player never receives
//! a cloud cookie, a remote path or a signed download URL.
use cirroport_baidu::RemoteFile;
use rand::RngCore;
use std::{io, process::Command, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinSet,
    time::timeout,
};

pub fn mime(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mov" => "video/quicktime",
        "wmv" => "video/x-ms-wmv",
        "flv" => "video/x-flv",
        "ts" => "video/mp2t",
        _ => return None,
    })
}

enum Source {
    Baidu(RemoteFile),
    #[cfg(test)]
    Fixture(Vec<u8>),
}

struct Video {
    path: String,
    host: String,
    content_type: &'static str,
    size: u64,
    source: Source,
}

pub struct Session {
    listener: TcpListener,
    video: Arc<Video>,
}

impl Session {
    pub async fn open(file: RemoteFile, size: u64, ext: &str) -> Option<Self> {
        if size == 0 {
            return None;
        }
        // Fail early if the account cannot stream this file.
        file.copy_range(0, 0, &mut tokio::io::sink()).await.ok()?;
        Self::bind(Source::Baidu(file), size, ext).await
    }

    async fn bind(source: Source, size: u64, ext: &str) -> Option<Self> {
        let content_type = mime(ext)?;
        let listener = TcpListener::bind("127.0.0.1:0").await.ok()?;
        let host = listener.local_addr().ok()?.to_string();
        let mut token = [0u8; 16];
        rand::rngs::OsRng.try_fill_bytes(&mut token).ok()?;
        let path = format!("/{:032x}/video.{ext}", u128::from_be_bytes(token));
        Some(Self {
            listener,
            video: Arc::new(Video {
                path,
                host,
                size,
                content_type,
                source,
            }),
        })
    }
    pub fn url(&self) -> String {
        format!("http://{}{}", self.video.host, self.video.path)
    }

    pub async fn serve(self) {
        let mut clients = JoinSet::new();
        loop {
            tokio::select! {
                _=clients.join_next(), if !clients.is_empty()=>{},
                _=tokio::time::sleep(Duration::from_secs(120)), if clients.is_empty()=>break,
                result=self.listener.accept(), if clients.len()<3=>{
                    let Ok((peer,_))=result else {break};
                    let video=self.video.clone();
                    clients.spawn(async move { let _ = video.respond(peer).await; });
                }
            }
        }
        // Dropping the set also cancels open reads when the dialog is closed.
    }
}

fn byte_range(value: &str, size: u64) -> Option<(u64, u64)> {
    let (a, b) = value.trim().strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    if a.is_empty() {
        let suffix = b.parse::<u64>().ok()?;
        return (suffix > 0).then_some((size.saturating_sub(suffix), last));
    }
    let start = a.parse::<u64>().ok()?;
    let end = if b.is_empty() {
        last
    } else {
        b.parse::<u64>().ok()?.min(last)
    };
    (start <= end).then_some((start, end))
}

impl Video {
    async fn respond(&self, mut peer: TcpStream) -> io::Result<()> {
        let mut data = [0; 8192];
        let count = timeout(Duration::from_secs(5), async {
            let mut n = 0;
            while n < data.len() {
                let read = peer.read(&mut data[n..]).await?;
                if read == 0 {
                    break;
                }
                let from = n.saturating_sub(3);
                n += read;
                if data[from..n].windows(4).any(|b| b == b"\r\n\r\n") {
                    break;
                }
            }
            Ok::<_, io::Error>(n)
        })
        .await??;
        let mut headers = [httparse::EMPTY_HEADER; 48];
        let mut req = httparse::Request::new(&mut headers);
        let valid = matches!(req.parse(&data[..count]), Ok(httparse::Status::Complete(_)))
            && matches!(req.method, Some("GET" | "HEAD"))
            && req.path == Some(&self.path)
            && req
                .headers
                .iter()
                .all(|h| !h.name.eq_ignore_ascii_case("origin"))
            && req
                .headers
                .iter()
                .any(|h| h.name.eq_ignore_ascii_case("host") && h.value == self.host.as_bytes());
        if !valid {
            return peer
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
                )
                .await;
        }
        let mut ranges = req
            .headers
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case("range"));
        let (status, extra, mut start, end) = if let Some(header) = ranges.next() {
            let span = std::str::from_utf8(header.value)
                .ok()
                .and_then(|s| byte_range(s, self.size))
                .filter(|_| ranges.next().is_none());
            let Some((a, b)) = span else {
                return peer.write_all(format!("HTTP/1.1 416 Range Not Satisfiable\r\nConnection: close\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\n\r\n",self.size).as_bytes()).await;
            };
            (
                "206 Partial Content",
                format!("Content-Range: bytes {a}-{b}/{}\r\n", self.size),
                a,
                b,
            )
        } else {
            ("200 OK", String::new(), 0, self.size - 1)
        };
        let response=format!("HTTP/1.1 {status}\r\n{extra}Content-Type: {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",self.content_type,end-start+1);
        peer.write_all(response.as_bytes()).await?;
        if req.method == Some("HEAD") {
            return Ok(());
        }
        while start <= end {
            let last = start.saturating_add(4 * 1024 * 1024 - 1).min(end);
            match &self.source {
                Source::Baidu(file) => {
                    timeout(
                        Duration::from_secs(120),
                        file.copy_range(start, last, &mut peer),
                    )
                    .await?
                    .map_err(|_| io::Error::other("中断视频读取"))?;
                }
                #[cfg(test)]
                Source::Fixture(bytes) => {
                    peer.write_all(&bytes[start as usize..=last as usize])
                        .await?
                }
            }
            start = last + 1;
        }
        peer.shutdown().await
    }
}

pub fn launch(url: &str) -> bool {
    #[cfg(windows)]
    {
        for relative in [
            r"VideoLAN\VLC\vlc.exe",
            r"DAUM\PotPlayer\PotPlayerMini64.exe",
            r"DAUM\PotPlayer\PotPlayerMini.exe",
            r"mpv\mpv.exe",
            r"Windows Media Player\wmplayer.exe",
        ] {
            for root in ["ProgramFiles", "ProgramFiles(x86)"]
                .into_iter()
                .filter_map(std::env::var_os)
            {
                let path = std::path::PathBuf::from(root).join(relative);
                if path.is_file() && Command::new(path).arg(url).spawn().is_ok() {
                    return true;
                }
            }
        }
        false
    }
    #[cfg(target_os = "macos")]
    {
        let player = if std::path::Path::new("/Applications/VLC.app").exists() {
            "VLC"
        } else {
            "QuickTime Player"
        };
        Command::new("open")
            .args(["-a", player, url])
            .spawn()
            .is_ok()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        for player in ["mpv", "vlc", "totem"] {
            if let Ok(mut child) = Command::new(player).arg(url).spawn() {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn byte_ranges_support_seeking_and_suffixes() {
        for (v, expect) in [
            ("3-", Some((3, 9))),
            ("2-4", Some((2, 4))),
            ("-3", Some((7, 9))),
            ("2-999", Some((2, 9))),
            ("10-", None),
            ("9-1", None),
            ("-0", None),
            ("1-3,5-6", None),
        ] {
            assert_eq!(byte_range(&format!("bytes={v}"), 10), expect);
        }
    }
    #[tokio::test]
    async fn player_can_seek_but_only_in_the_active_file() {
        let s = Session::bind(Source::Fixture(b"abcdefghij".to_vec()), 10, "mp4")
            .await
            .unwrap();
        let host = s.video.host.clone();
        let path = s.video.path.clone();
        let serving = tokio::spawn(s.serve());
        for (method, uri, extra, status, body) in [
            ("HEAD", path.as_str(), "", "200", ""),
            ("GET", &path, "", "200", "abcdefghij"),
            ("GET", &path, "Range: bytes=3-5\r\n", "206", "def"),
            ("GET", &path, "Range: bytes=99-\r\n", "416", ""),
            ("GET", &path, "Origin: https://example.org\r\n", "404", ""),
            ("GET", "/other", "", "404", ""),
            ("POST", &path, "", "404", ""),
        ] {
            let mut client = TcpStream::connect(&host).await.unwrap();
            client
                .write_all(
                    format!("{method} {uri} HTTP/1.1\r\nHost: {host}\r\n{extra}\r\n").as_bytes(),
                )
                .await
                .unwrap();
            let mut answer = String::new();
            client.read_to_string(&mut answer).await.unwrap();
            assert!(answer.starts_with(&format!("HTTP/1.1 {status}")));
            assert_eq!(answer.split_once("\r\n\r\n").unwrap().1, body);
        }
        serving.abort();
        let _ = serving.await;
        assert!(TcpStream::connect(&host).await.is_err());
    }
}
