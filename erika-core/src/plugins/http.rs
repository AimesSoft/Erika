//! Bounded plugin HTTP. A request belongs to one runtime/resolve round, never
//! to a URL-keyed global cache. Dropping Pending invalidates its completion.
use serde_json::{Map, Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(not(target_arch = "wasm32"))]
mod native;

pub(super) struct Request {
    url: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
    resolver: bool,
    timeout: Duration,
    limit: usize,
}

impl Request {
    pub fn resolver(url: &str, headers: &Value) -> Result<Self, String> {
        let mut request = Self::fetch(url, &json!({"headers":headers}))?;
        request.resolver = true;
        request.timeout = Duration::from_secs(20);
        request.limit = 4 << 20;
        Ok(request)
    }

    pub fn danmaku(url: &str, headers: &Value) -> Result<Self, String> {
        let mut request = Self::fetch(url, &json!({"headers":headers}))?;
        request.timeout = Duration::from_secs(20);
        request.limit = 16 << 20;
        Ok(request)
    }

    pub fn fetch(url: &str, options: &Value) -> Result<Self, String> {
        if !super::links::valid_media_url(url) {
            return Err("插件请求地址格式不正确".into());
        }
        if !options.is_null() && !options.is_object() {
            return Err("插件请求选项格式不正确".into());
        }
        let method = match options.get("method") {
            None => "GET".into(),
            Some(Value::String(method)) => method.to_ascii_uppercase(),
            _ => return Err("插件请求方法格式不正确".into()),
        };
        if method.is_empty()
            || method.len() > 32
            || !method
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
            || matches!(method.as_str(), "CONNECT" | "TRACE" | "TRACK")
        {
            return Err("插件请求方法不可用".into());
        }
        let body = match options.get("body") {
            None | Some(Value::Null) => None,
            Some(Value::String(body)) => Some(body.clone()),
            Some(body) => Some(body.to_string()),
        };
        if body.as_ref().is_some_and(|body| body.len() > 16 << 20)
            || body.is_some() && matches!(method.as_str(), "GET" | "HEAD")
        {
            return Err("插件请求正文过大或不适用于此方法".into());
        }
        let headers = super::links::playback_headers(options.get("headers"))
            .map_err(|_| "插件请求头格式不正确".to_string())?;
        Ok(Self {
            url: url.into(),
            method,
            headers,
            body,
            resolver: false,
            timeout: Duration::from_secs(60),
            limit: 16 << 20,
        })
    }

    fn response(
        &self,
        status: u16,
        headers: Map<String, Value>,
        bytes: Vec<u8>,
    ) -> Result<Value, String> {
        let body = if self.resolver {
            String::from_utf8_lossy(&bytes).into_owned()
        } else {
            String::from_utf8(bytes).map_err(|_| "插件响应不是 UTF-8 文本".to_string())?
        };
        Ok(if self.resolver {
            json!({"url":self.url,"status":status,"headers":headers,"body":body})
        } else {
            json!({"status":status,"ok":(200..300).contains(&status),"headers":headers,"body":body})
        })
    }
}

pub(super) struct Pending {
    cancelled: Arc<AtomicBool>,
    #[cfg(target_arch = "wasm32")]
    _cancel: futures_channel::oneshot::Sender<()>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

pub(super) fn start(
    request: Result<Request, String>,
    complete: impl FnOnce(Result<Value, String>) + Send + 'static,
) -> Pending {
    let cancelled = Arc::new(AtomicBool::new(false));
    let active = cancelled.clone();
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::thread::spawn(move || {
            if active.load(Ordering::Acquire) {
                return;
            }
            let answer = request.and_then(|request| native::execute(&request, &active));
            if !active.load(Ordering::Acquire) {
                complete(answer);
            }
        });
        Pending { cancelled }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let (send, receive) = futures_channel::oneshot::channel::<()>();
        wasm_bindgen_futures::spawn_local(async move {
            let answer = futures_lite::future::or(
                async {
                    let _ = receive.await;
                    None
                },
                async {
                    Some(match request {
                        Ok(request) => browser::execute(&request).await,
                        Err(error) => Err(error),
                    })
                },
            )
            .await;
            if let Some(answer) = answer
                && !active.load(Ordering::Acquire)
            {
                complete(answer);
            }
        });
        Pending {
            cancelled,
            _cancel: send,
        }
    }
}

pub(super) fn decompress_danmaku_bytes(
    bytes: &[u8],
    content_encoding: Option<&str>,
) -> Result<String, String> {
    use std::io::Read;
    const MAX_DECOMPRESSED: u64 = 64 << 20;
    if bytes.is_empty() {
        return Err("弹幕内容为空".into());
    }
    let looks_plain = |data: &[u8]| -> bool {
        let trimmed = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
        let first = trimmed.iter().copied().find(|b| !b.is_ascii_whitespace());
        matches!(first, Some(b'<' | b'{' | b'['))
    };
    if looks_plain(bytes) {
        return Ok(String::from_utf8_lossy(bytes).into_owned());
    }
    let read_limited = |reader: Box<dyn Read + '_>| -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        reader
            .take(MAX_DECOMPRESSED + 1)
            .read_to_end(&mut out)
            .map_err(|e| format!("弹幕解压失败：{e}"))?;
        if out.len() as u64 > MAX_DECOMPRESSED {
            return Err("弹幕解压后体积过大".into());
        }
        if out.is_empty() {
            return Err("弹幕解压结果为空".into());
        }
        Ok(out)
    };
    let try_gzip = || read_limited(Box::new(flate2::read::GzDecoder::new(bytes)));
    let try_raw_deflate = || read_limited(Box::new(flate2::read::DeflateDecoder::new(bytes)));
    let try_zlib = || read_limited(Box::new(flate2::read::ZlibDecoder::new(bytes)));

    let encoding = content_encoding
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let decoded = if bytes.starts_with(&[0x1f, 0x8b]) || encoding.contains("gzip") {
        try_gzip()
            .or_else(|_| try_raw_deflate())
            .or_else(|_| try_zlib())
    } else if encoding.contains("deflate") {
        // Bilibili comment.bilibili.com/{cid}.xml returns raw RFC 1951 deflate;
        // fallback covers RFC 1950 zlib streams also labeled `deflate`.
        if bytes.len() >= 2 && bytes[0] == 0x78 {
            try_zlib().or_else(|_| try_raw_deflate())
        } else {
            try_raw_deflate().or_else(|_| try_zlib())
        }
    } else {
        if bytes.len() >= 2 && bytes[0] == 0x78 {
            try_zlib()
                .or_else(|_| try_raw_deflate())
                .or_else(|_| try_gzip())
        } else {
            try_raw_deflate()
                .or_else(|_| try_zlib())
                .or_else(|_| try_gzip())
        }
        .or_else(|_| {
            std::str::from_utf8(bytes)
                .map(|_| bytes.to_vec())
                .map_err(|_| "无法识别或解压弹幕响应".to_string())
        })
    }?;
    Ok(String::from_utf8_lossy(&decoded).into_owned())
}

pub(super) fn start_danmaku(
    request: Result<Request, String>,
    complete: impl FnOnce(Result<String, String>) + Send + 'static,
) -> Pending {
    let cancelled = Arc::new(AtomicBool::new(false));
    let active = cancelled.clone();
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::thread::spawn(move || {
            if active.load(Ordering::Acquire) {
                return;
            }
            let answer = request.and_then(|request| {
                let (bytes, encoding) = native::execute_bytes(&request, &active)?;
                decompress_danmaku_bytes(&bytes, encoding.as_deref())
            });
            if !active.load(Ordering::Acquire) {
                complete(answer);
            }
        });
        Pending { cancelled }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let (send, receive) = futures_channel::oneshot::channel::<()>();
        wasm_bindgen_futures::spawn_local(async move {
            let answer = futures_lite::future::or(
                async {
                    let _ = receive.await;
                    None
                },
                async {
                    Some(match request {
                        Ok(request) => browser::execute_bytes(&request)
                            .await
                            .and_then(|(bytes, encoding)| {
                                decompress_danmaku_bytes(&bytes, encoding.as_deref())
                            }),
                        Err(error) => Err(error),
                    })
                },
            )
            .await;
            if let Some(answer) = answer
                && !active.load(Ordering::Acquire)
            {
                complete(answer);
            }
        });
        Pending {
            cancelled,
            _cancel: send,
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
