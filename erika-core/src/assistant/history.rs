//! Each conversation is an independent record. The first line is a small index
//! entry so the desktop list can open without decoding old messages or sessions.
use bern::{CommandError, agent::SessionSnapshot};
use erika_protocol::erika::{ChatLine, ChatRole, ChatThread, DocBlock};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(remote = "ChatRole")]
enum Role {
    User,
    Assistant,
    Tool,
    Status,
    Error,
    Reasoning,
    Source,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "ChatLine")]
struct LineFields {
    id: i64,
    #[serde(with = "Role")]
    kind: ChatRole,
    title: String,
    text: String,
    expanded: bool,
    #[serde(skip)]
    blocks: Vec<DocBlock>,
}
#[derive(Serialize, Deserialize)]
pub(super) struct SavedLine(#[serde(with = "LineFields")] pub ChatLine);

#[derive(Serialize, Deserialize)]
#[serde(remote = "ChatThread")]
struct ThreadFields {
    id: String,
    title: String,
    updated: i64,
}
#[derive(Serialize, Deserialize)]
struct Header(#[serde(with = "ThreadFields")] ChatThread);

#[derive(Serialize, Deserialize)]
pub(super) struct Transcript {
    pub session: SessionSnapshot,
    pub lines: Vec<SavedLine>,
    pub interrupted: bool,
}

fn failure(error: impl std::fmt::Display) -> CommandError {
    CommandError::new("chat_history", format!("无法读写对话记录：{error}"))
}

fn encode(header: &ChatThread, transcript: &Transcript) -> Result<Vec<u8>, CommandError> {
    let mut bytes = serde_json::to_vec(&Header(header.clone())).map_err(failure)?;
    bytes.push(b'\n');
    serde_json::to_writer(&mut bytes, transcript).map_err(failure)?;
    Ok(bytes)
}

fn decode(bytes: &[u8]) -> Result<Transcript, CommandError> {
    let start = bytes
        .iter()
        .position(|b| *b == b'\n')
        .ok_or_else(|| failure("记录不完整"))?;
    serde_json::from_slice(&bytes[start + 1..]).map_err(failure)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) mod store {
    use super::*;
    use bern::storage::Store;
    use std::{
        fs,
        io::{BufRead, BufReader},
        path::PathBuf,
    };

    fn folder() -> Result<PathBuf, CommandError> {
        bern::storage::data_dir()
            .map(|d| d.join("assistant-history"))
            .ok_or_else(|| failure("无可用的数据目录"))
    }
    pub fn list() -> Result<Vec<ChatThread>, CommandError> {
        let entries = match fs::read_dir(folder()?) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(failure(e)),
        };
        let mut rows = Vec::new();
        for entry in entries {
            let path = entry.map_err(failure)?.path();
            if path.extension().and_then(|x| x.to_str()) != Some("chat") {
                continue;
            }
            let mut header = String::new();
            BufReader::new(fs::File::open(&path).map_err(failure)?)
                .read_line(&mut header)
                .map_err(failure)?;
            let Header(row) = serde_json::from_str(&header).map_err(failure)?;
            if path.file_stem().and_then(|x| x.to_str()) == Some(&row.id) {
                rows.push(row);
            }
        }
        Ok(rows)
    }
    pub fn read(id: &str) -> Result<Transcript, CommandError> {
        let bytes = Store::directory(folder()?)
            .read(&format!("{id}.chat"))?
            .ok_or_else(|| failure("未找到这段对话"))?;
        decode(&bytes)
    }
    pub fn write(header: &ChatThread, transcript: &Transcript) -> Result<(), CommandError> {
        Store::directory(folder()?)
            .write(&format!("{}.chat", header.id), &encode(header, transcript)?)
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) mod store {
    use super::*;
    use web_sys::Storage;
    fn local() -> Result<(Storage, String), CommandError> {
        let storage = web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .ok_or_else(|| failure("浏览器本地存储不可用"))?;
        let app = bern::storage::application_id().ok_or_else(|| failure("缺少应用标识"))?;
        Ok((storage, format!("{app}.assistant-history.")))
    }
    pub fn list() -> Result<Vec<ChatThread>, CommandError> {
        let (storage, prefix) = local()?;
        let mut rows = Vec::new();
        for i in 0..storage.length().map_err(|_| failure("无法读取记录列表"))? {
            let Some(key) = storage.key(i).map_err(|_| failure("无法读取记录列表"))? else {
                continue;
            };
            if let Some(id) = key.strip_prefix(&prefix)
                && let Some(data) = storage
                    .get_item(&key)
                    .map_err(|_| failure("无法读取记录"))?
                && let Some((header, _)) = data.split_once('\n')
            {
                let Header(row) = serde_json::from_str(header).map_err(failure)?;
                if row.id == id {
                    rows.push(row);
                }
            }
        }
        Ok(rows)
    }
    pub fn read(id: &str) -> Result<Transcript, CommandError> {
        let (storage, prefix) = local()?;
        let data = storage
            .get_item(&format!("{prefix}{id}"))
            .map_err(|_| failure("读取失败"))?
            .ok_or_else(|| failure("未找到这段对话"))?;
        decode(data.as_bytes())
    }
    pub fn write(header: &ChatThread, transcript: &Transcript) -> Result<(), CommandError> {
        let (storage, prefix) = local()?;
        let data = String::from_utf8(encode(header, transcript)?).map_err(failure)?;
        storage
            .set_item(&format!("{prefix}{}", header.id), &data)
            .map_err(|_| failure("浏览器无法保存这段对话"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_round_trip_keeps_session_and_rebuilds_display_blocks() {
        let header = ChatThread {
            id: "example".into(),
            title: "两行\n标题".into(),
            updated: 9,
        };
        let line = ChatLine {
            id: 4,
            kind: ChatRole::Assistant,
            text: "## 前文".into(),
            title: String::new(),
            expanded: false,
            blocks: crate::markdown::chat_blocks("## 前文"),
        };
        let session = bern::agent::Session::default();
        session.specify_plan(vec!["核对候选".into()]).unwrap();
        let bytes = encode(
            &header,
            &Transcript {
                session: session.snapshot().unwrap(),
                lines: vec![SavedLine(line)],
                interrupted: false,
            },
        )
        .unwrap();
        let first = bytes.split(|b| *b == b'\n').next().unwrap();
        let Header(saved_header) = serde_json::from_slice(first).unwrap();
        assert_eq!(saved_header.title, header.title);
        let saved = decode(&bytes).unwrap();
        assert_eq!(saved.lines[0].0.text, "## 前文");
        assert!(saved.lines[0].0.blocks.is_empty());
        assert_eq!(saved.session.plan.steps, ["核对候选"]);
        assert!(!saved.interrupted);
        assert!(decode(first).is_err());
    }
}
