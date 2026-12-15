//! Authenticated, bounded reads for text, image and document previews.
use super::NetdiskClient;
use anyhow::{ensure, Result};
use reqwest::{header, StatusCode, Url};
use tokio::io::{AsyncWrite, AsyncWriteExt};

/// Keep the signed address and account headers inside the Baidu transport.
pub struct RemoteFile {
    client: reqwest::Client,
    url: Url,
    cookie: header::HeaderValue,
    size: u64,
}

fn media_url(url: &str) -> Result<Url> {
    let mut url = Url::parse(url)?;
    let host = url.domain().unwrap_or_default();
    ensure!(
        (host.ends_with(".baidupcs.com") || host.ends_with(".baidu.com"))
            && matches!(url.scheme(), "http" | "https")
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none(),
        "无法识别预览地址"
    );
    let _ = url.set_scheme("https");
    Ok(url)
}

impl NetdiskClient {
    pub async fn open_preview(&self, path: &str, size: u64) -> Result<RemoteFile> {
        let address = self.get_download_url(path, 0).await?;
        let mut cookie = header::HeaderValue::from_str(&format!("BDUSS={}", self.bduss()))?;
        cookie.set_sensitive(true);
        let client = reqwest::Client::builder()
            .https_only(true)
            .referer(false)
            .user_agent(&self.mobile_user_agent)
            .connect_timeout(std::time::Duration::from_secs(8))
            .pool_max_idle_per_host(2)
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()?;
        Ok(RemoteFile {
            client,
            url: media_url(&address)?,
            cookie,
            size,
        })
    }
}

impl RemoteFile {
    /// The range is inclusive. Reject ignored ranges, stale metadata, partial
    /// failures and error pages before writing any bytes to the reader.
    pub async fn copy_range<W: AsyncWrite + Unpin>(
        &self,
        start: u64,
        end: u64,
        out: &mut W,
    ) -> Result<()> {
        ensure!(start <= end && end < self.size, "超出文件范围");
        let mut response = self
            .client
            .get(self.url.clone())
            .header(header::COOKIE, self.cookie.clone())
            .header(header::RANGE, format!("bytes={start}-{end}"))
            .header(header::ACCEPT_ENCODING, "identity")
            .send()
            .await?;
        let expected = format!("bytes {start}-{end}/{}", self.size);
        let mut remaining = end - start + 1;
        let partial = response.status() == StatusCode::PARTIAL_CONTENT
            && response
                .headers()
                .get(header::CONTENT_RANGE)
                .is_some_and(|v| v == expected.as_str());
        let full = response.status() == StatusCode::OK
            && start == 0
            && remaining == self.size
            && response.content_length() == Some(remaining);
        ensure!(partial || full, "网盘未返回请求的文件范围");
        while remaining != 0 {
            let Some(bytes) =
                tokio::time::timeout(std::time::Duration::from_secs(18), response.chunk())
                    .await??
            else {
                anyhow::bail!("文件响应不完整")
            };
            ensure!(bytes.len() as u64 <= remaining, "文件超出范围");
            out.write_all(&bytes).await?;
            remaining -= bytes.len() as u64;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    #[test]
    fn preview_hosts_are_restricted() {
        assert_eq!(
            media_url("http://d.pcs.baidu.com/file").unwrap().scheme(),
            "https"
        );
        assert!(media_url("https://a.baidupcs.com/file").is_ok());
        for bad in [
            "https://pan.baidu.com.invalid/file",
            "https://baidu.com@localhost/file",
            "http://127.0.0.1/file",
            "file:///abc",
        ] {
            assert!(media_url(bad).is_err());
        }
    }
    #[tokio::test]
    async fn bounded_preview_validates_content_range_before_writing() {
        for (start, size, response, good) in [
            (
                1,
                8,
                "206 Partial Content\r\nContent-Range: bytes 1-3/8",
                true,
            ),
            (
                1,
                8,
                "206 Partial Content\r\nContent-Range: bytes 0-2/8",
                false,
            ),
            (1, 8, "200 OK", false),
            // An image or document requests the entire known file.
            (0, 3, "200 OK", true),
            (
                0,
                3,
                "206 Partial Content\r\nContent-Range: bytes 0-2/3",
                true,
            ),
            (0, 4, "200 OK", false),
            (
                0,
                3,
                "206 Partial Content\r\nContent-Range: bytes 0-2/4",
                false,
            ),
        ] {
            let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let file = RemoteFile {
                client: reqwest::Client::builder().no_proxy().build().unwrap(),
                url: Url::parse(&format!("http://{}/", server.local_addr().unwrap())).unwrap(),
                cookie: header::HeaderValue::from_static("local=only"),
                size,
            };
            let mock = tokio::spawn(async move {
                let (mut peer, _) = server.accept().await.unwrap();
                let mut header = [0; 2048];
                let bytes = peer.read(&mut header).await.unwrap();
                assert!(String::from_utf8_lossy(&header[..bytes])
                    .to_ascii_lowercase()
                    .contains(&format!("range: bytes={start}-{}", start + 2)));
                peer.write_all(
                    format!("HTTP/1.1 {response}\r\nContent-Length: 3\r\n\r\nabc").as_bytes(),
                )
                .await
                .unwrap();
            });
            let mut bytes = Vec::new();
            assert_eq!(
                file.copy_range(start, start + 2, &mut bytes).await.is_ok(),
                good
            );
            assert_eq!(bytes, if good { b"abc".to_vec() } else { vec![] });
            mock.await.unwrap();
        }
    }
}
