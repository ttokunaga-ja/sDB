//! 公開資料の取得。

use std::time::Duration;

use anyhow::{Context, Result};
use ureq::http::header::{CONTENT_TYPE, HeaderName, LAST_MODIFIED};

const USER_AGENT: &str = "sDB-mext-downloader/1.0";
const TIMEOUT: Duration = Duration::from_secs(60);
const ATTEMPTS: u32 = 3;
const MAX_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Default)]
pub struct Response {
    pub body: Vec<u8>,
    pub content_type: String,
    pub last_modified: String,
}

/// テストではネットワークを使わない実装に差し替える。
pub type Fetch = dyn Fn(&str) -> Result<Response> + Sync;

pub fn get(url: &str) -> Result<Response> {
    let mut attempt = 1;
    loop {
        match request(url) {
            Ok(response) => return Ok(response),
            Err(error) if attempt == ATTEMPTS => return Err(error).with_context(|| format!("cannot download {url}")),
            Err(_) => std::thread::sleep(Duration::from_secs(2) * attempt),
        }
        attempt += 1;
    }
}

fn request(url: &str) -> Result<Response, ureq::Error> {
    let mut response =
        ureq::get(url).config().https_only(true).timeout_global(Some(TIMEOUT)).user_agent(USER_AGENT).build().call()?;
    let header = |name: HeaderName| {
        response.headers().get(name).and_then(|value| value.to_str().ok()).unwrap_or_default().to_owned()
    };
    let (content_type, last_modified) = (header(CONTENT_TYPE), header(LAST_MODIFIED));
    let body = response.body_mut().with_config().limit(MAX_BYTES).read_to_vec()?;
    Ok(Response { body, content_type, last_modified })
}

pub fn now() -> String {
    jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}
