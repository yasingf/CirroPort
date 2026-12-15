use super::BaiduDrive;
use cirroport_engine::netdisk::ShareSetResponse;

impl BaiduDrive {
    pub async fn create_share(
        &self,
        paths: &[String],
        days: i32,
        code: &str,
    ) -> Result<(String, String), String> {
        if paths.is_empty()
            || paths.iter().any(|s| {
                !s.starts_with('/')
                    || s[1..]
                        .split('/')
                        .any(|p| matches!(p, "" | "." | "..") || p.contains('\0'))
            })
        {
            return Err("请重新选择文件".into());
        }
        let result = self
            .client
            .share_set(paths, days, code)
            .await
            .map_err(|_| "未能确认创建结果，请先在百度网盘查看我的分享".to_owned())?;
        parse_share(result, code)
    }
}

fn parse_share(response: ShareSetResponse, requested: &str) -> Result<(String, String), String> {
    if response.errno != 0 {
        return Err(response.error_reason());
    }
    let link = response.link.trim();
    let path = link
        .strip_prefix("https://pan.baidu.com/s/")
        .or_else(|| link.strip_prefix("http://pan.baidu.com/s/"))
        .and_then(|path| path.split(['?', '#']).next())
        .filter(|id| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
        .ok_or("未收到有效链接，请在百度网盘查看我的分享")?;
    let pass = if response.pwd.is_empty() {
        requested
    } else {
        &response.pwd
    };
    if pass.len() != 4 || !pass.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("提取码异常，请在百度网盘查看我的分享".into());
    }
    Ok((format!("https://pan.baidu.com/s/{path}"), pass.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_copy_returned_baidu_links_and_handle_absent_password() {
        let mut r = ShareSetResponse {
            errno: 0,
            link: "http://pan.baidu.com/s/1sample_a-b?pwd=q123".into(),
            pwd: String::new(),
            shareid: 44,
            errmsg: String::new(),
            show_msg: String::new(),
        };
        assert_eq!(
            parse_share(r.clone(), "q123"),
            Ok(("https://pan.baidu.com/s/1sample_a-b".into(), "q123".into()))
        );
        r.pwd = "ab89".into();
        assert_eq!(parse_share(r.clone(), "q123").unwrap().1, "ab89");
        r.link = "https://pan.baidu.com.invalid/s/1sample".into();
        assert!(parse_share(r.clone(), "q123").is_err());
        r.errno = -6;
        assert!(parse_share(r, "q123").unwrap_err().contains("重新登录"));
    }
}
