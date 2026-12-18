//! SHA-256-verified HTTPS downloads for external JavaScript bundles declared
//! under `pack.json`'s `requires`.
use sha2::{Digest, Sha256};
use std::sync::OnceLock;
use std::time::Duration;

const EXTERNAL_LIMIT: u64 = 32 << 20;
const JSDELIVR_MIRRORS: [&str; 2] = [
    "https://fastly.jsdelivr.net/",
    "https://gcore.jsdelivr.net/",
];

fn external_http_agent() -> &'static ureq::Agent {
    static EXTERNAL_AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    EXTERNAL_AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .https_only(true)
            .build()
            .into()
    })
}

fn external_candidates(address: &str) -> Vec<String> {
    let mut urls = vec![address.to_string()];
    if let Some(rest) = address.strip_prefix("https://cdn.jsdelivr.net/") {
        for mirror in JSDELIVR_MIRRORS {
            urls.push(format!("{mirror}{rest}"));
        }
    }
    urls
}

fn validate_script_text(bytes: &[u8]) -> Result<&str, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "外部脚本不是 UTF-8 文本".to_string())?;
    let start = text
        .trim_start_matches('\u{feff}')
        .trim_start()
        .to_ascii_lowercase();
    if start.starts_with("<!doctype html") || start.starts_with("<html") {
        return Err("服务器返回了 HTML 页面而不是脚本".into());
    }
    if text.trim().is_empty() {
        return Err("外部脚本为空".into());
    }
    Ok(text)
}

/// Download an HTTPS external script up to `EXTERNAL_LIMIT` and verify its
/// exact SHA-256 digest before returning any bytes to the caller.
pub(super) fn fetch_verified_external(
    address: &str,
    expected_sha256: &str,
) -> Result<Vec<u8>, String> {
    if !address.starts_with("https://") {
        return Err("外部脚本地址必须使用 https://".into());
    }
    let expected = expected_sha256.trim().to_ascii_lowercase();
    let mut failures = Vec::new();
    for (attempt, candidate) in external_candidates(address).iter().enumerate() {
        let result = (|| -> Result<Vec<u8>, String> {
            let mut response = external_http_agent()
                .get(candidate)
                .call()
                .map_err(|e| e.to_string())?;
            if response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| {
                    value.split(';').next().is_some_and(|mime| {
                        matches!(
                            mime.trim().to_ascii_lowercase().as_str(),
                            "text/html" | "application/xhtml+xml"
                        )
                    })
                })
            {
                return Err("服务器返回了 HTML 页面而不是脚本".into());
            }
            let bytes = response
                .body_mut()
                .with_config()
                .limit(EXTERNAL_LIMIT)
                .read_to_vec()
                .map_err(|e| e.to_string())?;
            if bytes.len() as u64 > EXTERNAL_LIMIT {
                return Err(format!("外部脚本超过 {} MiB", EXTERNAL_LIMIT >> 20));
            }
            validate_script_text(&bytes)?;
            let actual = format!("{:x}", Sha256::digest(&bytes));
            if actual != expected {
                return Err(format!(
                    "SHA-256 校验失败（期望 {expected}，实际 {actual}）"
                ));
            }
            Ok(bytes)
        })();
        match result {
            Ok(bytes) => return Ok(bytes),
            Err(error) => {
                let label = if attempt == 0 {
                    "原站"
                } else {
                    JSDELIVR_MIRRORS[attempt - 1]
                };
                failures.push(format!("{label}：{error}"));
            }
        }
    }
    Err(format!("外部脚本下载校验失败（{}）", failures.join("；")))
}
