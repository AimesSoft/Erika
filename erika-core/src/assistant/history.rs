//! Each conversation is an independent record. The first line is a small index
//! entry so the desktop list can open without decoding old messages or sessions.
use bern::{CommandError, agent::SessionSnapshot, date::CalendarDate};
use chrono::{Datelike, Local, NaiveDate, TimeZone};
use erika_protocol::erika::{
    ChatDay, ChatHistory, ChatHistoryRow, ChatLine, ChatRole, ChatThread, DocBlock,
};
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
    #[serde(skip)]
    blocks: Vec<DocBlock>,
}
// Keep the flat on-disk format readable by previous versions. Expansion is
// local to the current view and is never restored from an older transcript.
#[derive(Serialize, Deserialize)]
pub(super) struct SavedLine {
    #[serde(flatten, with = "LineFields")]
    pub line: ChatLine,
    #[serde(default)]
    pub expanded: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "ChatThread")]
struct ThreadFields {
    id: String,
    title: String,
    updated: i64,
}
#[derive(Serialize, Deserialize)]
struct Header(#[serde(with = "ThreadFields")] ChatThread);

/// Filter the newest-first index before deciding where to place date headers.
pub(super) fn listing(
    threads: &[ChatThread],
    text: &str,
    recent: bool,
    today: NaiveDate,
) -> ChatHistory {
    let query = text.trim().to_lowercase();
    let mut previous = None;
    let rows: Vec<_> = threads
        .iter()
        .filter(|thread| query.is_empty() || thread.title.to_lowercase().contains(&query))
        .take(if recent { 3 } else { usize::MAX })
        .map(|thread| {
            let date = Local
                .timestamp_millis_opt(thread.updated)
                .single()
                .map(|time| time.date_naive())
                .unwrap_or_default();
            let day = match (today - date).num_days() {
                0 => ChatDay::Today,
                1 => ChatDay::Yesterday,
                _ => ChatDay::Date {
                    day: CalendarDate::new(
                        date.year().into(),
                        date.month().into(),
                        date.day().into(),
                    ),
                },
            };
            ChatHistoryRow {
                id: thread.id.clone(),
                title: thread.title.clone(),
                day,
                starts_day: previous.replace(date) != Some(date),
            }
        })
        .collect();
    ChatHistory {
        empty: rows.is_empty(),
        rows,
    }
}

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

    #[cfg(not(test))]
    fn folder() -> Result<PathBuf, CommandError> {
        bern::storage::data_dir()
            .map(|d| d.join("assistant-history"))
            .ok_or_else(|| failure("无可用的数据目录"))
    }
    #[cfg(test)]
    pub(in crate::assistant) fn folder() -> Result<PathBuf, CommandError> {
        // Never read or modify the host's conversations in a test.
        thread_local! {
            static ROOT: PathBuf = std::env::temp_dir().join(format!("chat-{}", uuid::Uuid::new_v4()));
        }
        Ok(ROOT.with(Clone::clone))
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
    pub fn delete(id: &str) -> Result<(), CommandError> {
        if id.is_empty() || id.contains(['/', '\\', ':']) {
            return Err(failure("无效的对话标识"));
        }
        fs::remove_file(folder()?.join(format!("{id}.chat"))).map_err(failure)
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
    pub fn delete(id: &str) -> Result<(), CommandError> {
        let (storage, prefix) = local()?;
        storage
            .remove_item(&format!("{prefix}{id}"))
            .map_err(|_| failure("浏览器无法删除这段对话"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recent_and_search_group_matching_titles_by_local_day() {
        let today = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let thread = |id: &str, title: &str, days: i64| {
            let date = today - chrono::TimeDelta::days(days);
            ChatThread {
                id: id.to_string(),
                title: title.to_string(),
                updated: date
                    .and_hms_opt(12, 0, 0)
                    .unwrap()
                    .and_local_timezone(Local)
                    .single()
                    .unwrap()
                    .timestamp_millis(),
            }
        };
        let threads = [
            thread("a", "整理媒体库", 0),
            thread("b", "OVA 分集", 0),
            thread("c", "查找字幕", 1),
            thread("d", "Ova 推荐", 2),
        ];
        let recent = listing(&threads, "", true, today);
        assert_eq!(recent.rows.len(), 3);
        assert!(recent.rows[0].starts_day && !recent.rows[1].starts_day);
        assert!(matches!(recent.rows[0].day, ChatDay::Today));
        assert!(recent.rows[2].starts_day && matches!(recent.rows[2].day, ChatDay::Yesterday));

        let matches = listing(&threads, " ova ", false, today);
        assert!(!matches.empty && matches.rows.len() == 2);
        assert!(matches.rows.iter().all(|row| row.starts_day));
        assert_eq!(matches.rows[0].id, "b");
        assert_eq!(matches.rows[1].id, "d");
        assert!(
            matches!(matches.rows[1].day, ChatDay::Date { day } if day == CalendarDate::new(2025, 12, 30))
        );
        assert!(listing(&threads, "未找到", false, today).empty);
    }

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
            blocks: crate::markdown::chat_blocks("## 前文"),
        };
        let session = bern::agent::Session::default();
        session.specify_plan(vec!["核对候选".into()]).unwrap();
        let bytes = encode(
            &header,
            &Transcript {
                session: session.snapshot().unwrap(),
                lines: vec![SavedLine {
                    line,
                    expanded: true,
                }],
                interrupted: false,
            },
        )
        .unwrap();
        let first = bytes.split(|b| *b == b'\n').next().unwrap();
        let Header(saved_header) = serde_json::from_slice(first).unwrap();
        assert_eq!(saved_header.title, header.title);
        let saved = decode(&bytes).unwrap();
        assert_eq!(saved.lines[0].line.text, "## 前文");
        assert!(saved.lines[0].line.blocks.is_empty());
        assert_eq!(saved.session.plan.steps, ["核对候选"]);
        assert!(!saved.interrupted);
        assert!(decode(first).is_err());
    }
}
