use super::{NetdiskClient, BAIDU_APP_ID, CLIENT_TYPE};
use crate::auth::constants::API_QUOTA;
use reqwest::RequestBuilder;
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum QuotaError {
    #[error("连接失败")]
    Network,
    #[error("请求超时")]
    Timeout,
    #[error("HTTP {0}")]
    Http(u16),
    #[error("百度返回 {0}")]
    Provider(i64),
    #[error("请重新登录")]
    Login,
    #[error("容量数据不完整")]
    Invalid,
}

type Space = Result<(u64, u64), QuotaError>;

impl NetdiskClient {
    /// Query the same account as the file browser. The PCS API names total
    /// capacity "quota", while the web endpoint calls it "total".
    pub async fn get_quota(&self) -> Space {
        let pcs = self
            .client
            .get("https://pcs.baidu.com/rest/2.0/pcs/quota")
            .query(&[("method", "info")])
            .query(&[("app_id", BAIDU_APP_ID)])
            .header("User-Agent", &self.mobile_user_agent)
            .header("Cookie", self.bduss_cookie_header());
        let first = match request(pcs).await {
            Ok(space) => return Ok(space),
            Err(error) => error,
        };
        let web = match self.web_quota().await {
            Ok(space) => return Ok(space),
            Err(error) => error,
        };
        // Bound session refresh separately so that a slow login endpoint
        // cannot consume the entire budget for the last attempt.
        let _ = tokio::time::timeout(Duration::from_secs(5), self.refresh_web_token()).await;
        self.web_quota().await.map_err(|last| match last {
            QuotaError::Network | QuotaError::Timeout | QuotaError::Invalid => match web {
                QuotaError::Login | QuotaError::Provider(_) => web,
                _ if first == QuotaError::Login => first,
                _ => last,
            },
            _ => last,
        })
    }

    async fn web_quota(&self) -> Space {
        let mut req = self
            .client
            .get(API_QUOTA)
            .header("User-Agent", &self.web_user_agent)
            .header("Referer", "https://pan.baidu.com/disk/home")
            .header(
                "Cookie",
                self.collect_all_baidu_cookies()
                    .await
                    .map_err(|_| QuotaError::Login)?,
            )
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
            req = req.query(&[("bdstoken", token)]);
        }
        request(req).await
    }
}

async fn request(req: RequestBuilder) -> Space {
    let response = req
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                QuotaError::Timeout
            } else {
                QuotaError::Network
            }
        })?;
    if !response.status().is_success() {
        return Err(QuotaError::Http(response.status().as_u16()));
    }
    let json = response.json::<Value>().await.map_err(|e| {
        if e.is_timeout() {
            QuotaError::Timeout
        } else {
            QuotaError::Invalid
        }
    })?;
    parse_quota(&json)
}

fn parse_quota(value: &Value) -> Space {
    let number = |v: &Value| v.as_u64().or_else(|| v.as_str()?.parse().ok());
    for field in ["errno", "error_code"] {
        if let Some(code) = value.get(field) {
            let code = code
                .as_i64()
                .or_else(|| code.as_str()?.parse().ok())
                .ok_or(QuotaError::Invalid)?;
            match code {
                0 => (),
                -6 => return Err(QuotaError::Login),
                n => return Err(QuotaError::Provider(n)),
            }
        }
    }
    let total = number(&value["total"])
        .or_else(|| number(&value["quota"]))
        .filter(|&n| n > 0)
        .ok_or(QuotaError::Invalid)?;
    Ok((number(&value["used"]).ok_or(QuotaError::Invalid)?, total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_pcs_shape_and_preserves_provider_failures() {
        assert_eq!(
            parse_quota(&json!({"quota": "5497558138880", "used": "123"})),
            Ok((123, 5 << 40))
        );
        assert_eq!(
            parse_quota(&json!({"error_code": "31023", "quota":100, "used":23})),
            Err(QuotaError::Provider(31023))
        );
        assert_eq!(parse_quota(&json!({"errno": "-6"})), Err(QuotaError::Login));
    }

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
