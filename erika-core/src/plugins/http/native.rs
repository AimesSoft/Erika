use super::*;
use std::io::Read;
use std::sync::LazyLock;

/// Shared HTTP agent for plugin requests with bounded idle pooling so TLS and
/// TCP sessions are reused instead of rebuilding an agent per call.
static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(60)))
        .max_idle_connections(8)
        .max_idle_connections_per_host(2)
        .max_idle_age(Duration::from_secs(15))
        .build()
        .into()
});

pub(super) fn execute(request: &Request, cancelled: &AtomicBool) -> Result<Value, String> {
    let mut outgoing = ureq::http::Request::builder()
        .method(request.method.as_str())
        .uri(&request.url);
    for (key, value) in &request.headers {
        outgoing = outgoing.header(key.as_str(), value);
    }
    let outgoing = outgoing
        .body(request.body.clone().unwrap_or_default())
        .map_err(|_| "插件请求格式不正确".to_string())?;
    let mut configured = AGENT
        .configure_request(outgoing)
        .timeout_global(Some(request.timeout));
    if request.resolver {
        configured = configured.max_redirects(0);
    }
    let outgoing = configured.build();
    // Never return ureq's URL-bearing diagnostic to a plugin's public error UI.
    let mut response = AGENT
        .run(outgoing)
        .map_err(|_| "插件网络请求失败或超时".to_string())?;
    // Plugin HTTP is stateless across requests: do not keep Set-Cookie headers
    // in the shared agent jar for unrelated plugin calls.
    if response.headers().contains_key(ureq::http::header::SET_COOKIE) {
        AGENT.cookie_jar_lock().clear();
    }
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(key, value)| {
            Some((
                key.as_str().to_ascii_lowercase(),
                json!(value.to_str().ok()?),
            ))
        })
        .collect();
    let mut reader = response.body_mut().as_reader();
    let mut bytes = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err("插件请求已取消".into());
        }
        let read = reader
            .read(&mut chunk)
            .map_err(|_| "插件响应读取失败或超时".to_string())?;
        if read == 0 {
            break;
        }
        if bytes.len() + read > request.limit {
            return Err("插件响应过大".into());
        }
        bytes.extend_from_slice(&chunk[..read]);
    }
    request.response(status, headers, bytes)
}

pub(super) fn execute_bytes(
    request: &Request,
    cancelled: &AtomicBool,
) -> Result<(Vec<u8>, Option<String>), String> {
    let mut outgoing = ureq::http::Request::builder()
        .method(request.method.as_str())
        .uri(&request.url);
    for (key, value) in &request.headers {
        outgoing = outgoing.header(key.as_str(), value);
    }
    let outgoing = outgoing
        .body(request.body.clone().unwrap_or_default())
        .map_err(|_| "插件请求格式不正确".to_string())?;
    let outgoing = AGENT
        .configure_request(outgoing)
        .timeout_global(Some(request.timeout))
        .build();
    let mut response = AGENT
        .run(outgoing)
        .map_err(|_| "弹幕网络请求失败或超时".to_string())?;
    if response.headers().contains_key(ureq::http::header::SET_COOKIE) {
        AGENT.cookie_jar_lock().clear();
    }
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("弹幕请求返回状态码 {status}"));
    }
    let content_encoding = response
        .headers()
        .get(ureq::http::header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let mut reader = response.body_mut().as_reader();
    let mut bytes = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err("弹幕请求已取消".into());
        }
        let read = reader
            .read(&mut chunk)
            .map_err(|_| "弹幕响应读取失败或超时".to_string())?;
        if read == 0 {
            break;
        }
        if bytes.len() + read > request.limit {
            return Err("弹幕响应过大".into());
        }
        bytes.extend_from_slice(&chunk[..read]);
    }
    Ok((bytes, content_encoding))
}
