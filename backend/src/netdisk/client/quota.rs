use super::{NetdiskClient, BAIDU_APP_ID, CLIENT_TYPE};
use crate::auth::constants::API_QUOTA;
use anyhow::{ensure, Context, Result};
use serde_json::Value;

impl NetdiskClient {
    /// Used and total bytes in the current session. Login metadata can omit both.
    pub async fn get_quota(&self) -> Result<(u64, u64)> {
        if let Ok(space) = self.request_quota().await {
            return Ok(space);
        }
        // Some sessions need the web session cookie and a fresh token first.
        let _ = self
            .client
            .get("https://pan.baidu.com/disk/home")
            .header("User-Agent", &self.web_user_agent)
            .header("Cookie", self.collect_all_baidu_cookies().await?)
            .send()
            .await;
        let _ = self.fetch_bdstoken_with_panpsc().await;
        self.request_quota().await
    }

    async fn request_quota(&self) -> Result<(u64, u64)> {
        let mut request = self
            .client
            .get(API_QUOTA)
            .header("User-Agent", &self.web_user_agent)
            .header("Referer", "https://pan.baidu.com/disk/home")
            .header("Cookie", self.collect_all_baidu_cookies().await?)
            .query(&[
                ("checkfree", "1"),
                ("checkexpire", "1"),
                ("web", "1"),
                ("channel", "chunlei"),
            ])
            .query(&[("app_id", BAIDU_APP_ID), ("clienttype", CLIENT_TYPE)]);
        if let Some(token) = self
            .bdstoken
            .lock()
            .await
            .as_ref()
            .filter(|s| !s.is_empty())
        {
            request = request.query(&[("bdstoken", token)]);
        }
        let value = request
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        parse_quota(&value)
    }
}

fn parse_quota(value: &Value) -> Result<(u64, u64)> {
    let number = |field: &str| {
        value[field]
            .as_u64()
            .or_else(|| value[field].as_str()?.parse().ok())
    };
    ensure!(
        value.get("errno").is_none() || number("errno") == Some(0),
        "容量请求失败"
    );
    let total = number("total").filter(|&v| v != 0).context("缺少总容量")?;
    Ok((number("used").context("缺少已用容量")?, total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_empty_drives_and_large_byte_counts() {
        assert_eq!(
            parse_quota(&json!({"errno":0,"used":0,"total":"5497558138880"})).unwrap(),
            (0, 5 << 40)
        );
        assert_eq!(
            parse_quota(&json!({"errno":"0","used":"11","total":40})).unwrap(),
            (11, 40)
        );
    }

    #[test]
    fn never_substitutes_zero_for_missing_usage() {
        for bad in [
            json!({"total":50}),
            json!({"used":0,"total":0}),
            json!({"errno":-6,"used":1,"total":10}),
            json!({"used":-1,"total":10}),
        ] {
            assert!(parse_quota(&bad).is_err());
        }
    }
}
