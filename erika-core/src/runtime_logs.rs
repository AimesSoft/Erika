//! Runtime log bridge, querying, clipboard copy, and file export for Settings › Runtime Logs.

use crate::ErikaEngine;
use bern::CommandError;
use bern::logs::{Level, LogQuery};
use erika_protocol::erika::{Notice, RuntimeLogEntry, RuntimeLogLevel, RuntimeLogSnapshot};

pub(crate) fn to_bern_level(level: RuntimeLogLevel) -> Level {
    match level {
        RuntimeLogLevel::Error => Level::Error,
        RuntimeLogLevel::Warn => Level::Warn,
        RuntimeLogLevel::Info => Level::Info,
        RuntimeLogLevel::Debug => Level::Debug,
        RuntimeLogLevel::Trace => Level::Trace,
    }
}

pub(crate) fn from_bern_level(level: Level) -> RuntimeLogLevel {
    match level {
        Level::Error => RuntimeLogLevel::Error,
        Level::Warn => RuntimeLogLevel::Warn,
        Level::Info => RuntimeLogLevel::Info,
        Level::Debug => RuntimeLogLevel::Debug,
        Level::Trace => RuntimeLogLevel::Trace,
    }
}

fn format_time_ms(timestamp_ms: i64) -> String {
    #[cfg(feature = "bern-agent")]
    {
        if let Some(utc) = chrono::DateTime::from_timestamp_millis(timestamp_ms) {
            return utc
                .with_timezone(&chrono::Local)
                .format("%H:%M:%S%.3f")
                .to_string();
        }
    }
    let day_ms = timestamp_ms.rem_euclid(86_400_000);
    let hours = day_ms / 3_600_000;
    let minutes = (day_ms % 3_600_000) / 60_000;
    let seconds = (day_ms % 60_000) / 1_000;
    let millis = day_ms % 1_000;
    format!("{hours:02}:{minutes:02}:{seconds:02}.{millis:03}")
}

fn export_display_name(target: &str) -> String {
    if let Some(name) = bern::files::name(target).filter(|n| !n.trim().is_empty()) {
        return name;
    }
    target
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("erika-runtime.log")
        .to_string()
}

pub(crate) fn query_snapshot(
    level: RuntimeLogLevel,
    keyword: &str,
    limit: i64,
) -> RuntimeLogSnapshot {
    let limit = limit.clamp(1, 2_000) as usize;
    let filter = LogQuery::tail(limit)
        .min_level(to_bern_level(level))
        .keyword(keyword);
    let page = bern::logs::query(&filter);
    let entries: Vec<RuntimeLogEntry> = page
        .entries
        .into_iter()
        .map(|entry| {
            let raw_line = entry.format_line();
            let time = format_time_ms(entry.timestamp_ms);
            RuntimeLogEntry {
                seq: entry.seq.min(i64::MAX as u64) as i64,
                time,
                level: from_bern_level(entry.level),
                level_label: entry.level.tag().to_string(),
                source: entry.source.as_str().to_string(),
                target: entry.target,
                message: entry.message,
                raw_line,
            }
        })
        .collect();
    let latest_seq = entries
        .last()
        .map(|entry| entry.seq)
        .unwrap_or_else(|| page.latest_seq.min(i64::MAX as u64) as i64);
    let total = entries.len() as i64;
    let empty = entries.is_empty();
    RuntimeLogSnapshot {
        entries,
        latest_seq,
        dropped: page.dropped.min(i64::MAX as u64) as i64,
        total,
        empty,
    }
}

impl ErikaEngine {
    pub(crate) fn runtime_logs_wake(&mut self) {
        if self.log_subscription.is_none()
            && let Some(waker) = bern::wake::waker()
        {
            self.log_subscription = Some(bern::logs::subscribe_waker(waker));
        }
        let latest = bern::logs::latest_seq();
        if latest != self.observed_log_seq {
            self.observed_log_seq = latest;
            self.state.runtime_log_revision += 1;
        }
    }

    pub(crate) fn sync_runtime_logs_on_visit(&mut self) {
        self.runtime_logs_wake();
        let current = from_bern_level(bern::logs::level());
        if self.state.runtime_log_level != current {
            self.state.runtime_log_level = current;
            self.state.runtime_log_revision += 1;
        }
    }

    pub(crate) fn set_runtime_log_level_command(
        &mut self,
        level: RuntimeLogLevel,
    ) -> Result<(), CommandError> {
        bern::logs::set_level(to_bern_level(level.clone()));
        self.state.runtime_log_level = level;
        self.state.runtime_log_revision += 1;
        Ok(())
    }

    pub(crate) fn clear_runtime_logs_command(&mut self) -> Result<(), CommandError> {
        bern::logs::clear();
        self.observed_log_seq = bern::logs::latest_seq();
        self.state.runtime_log_revision += 1;
        self.notify(Notice::RuntimeLogsCleared);
        Ok(())
    }

    pub(crate) fn copy_runtime_logs_command(
        &mut self,
        level: RuntimeLogLevel,
        keyword: String,
    ) -> Result<(), CommandError> {
        let filter = LogQuery::default()
            .min_level(to_bern_level(level))
            .keyword(keyword);
        let text = bern::logs::export_text(&filter);
        if text.is_empty() {
            self.notify(Notice::RuntimeLogsEmpty);
            return Ok(());
        }
        match bern::platform::copy_text(&text) {
            Ok(()) => self.notify(Notice::RuntimeLogsCopied),
            Err(error) => self.notify(Notice::OperationFailed {
                reason: error.message,
            }),
        }
        Ok(())
    }

    pub(crate) fn copy_runtime_log_line_command(
        &mut self,
        line: String,
    ) -> Result<(), CommandError> {
        if line.is_empty() {
            return Ok(());
        }
        match bern::platform::copy_text(&line) {
            Ok(()) => self.notify(Notice::RuntimeLogLineCopied),
            Err(error) => self.notify(Notice::OperationFailed {
                reason: error.message,
            }),
        }
        Ok(())
    }

    pub(crate) fn export_runtime_logs_command(
        &mut self,
        target: String,
        level: RuntimeLogLevel,
        keyword: String,
    ) -> Result<(), CommandError> {
        if target.trim().is_empty() {
            return Ok(());
        }
        let filter = LogQuery::default()
            .min_level(to_bern_level(level))
            .keyword(keyword);
        let text = bern::logs::export_text(&filter);
        match bern::files::write(&target, text.as_bytes()) {
            Ok(()) => self.notify(Notice::RuntimeLogsExported {
                file: export_display_name(&target),
            }),
            Err(error) => self.notify(Notice::OperationFailed {
                reason: error.message,
            }),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erika_protocol::erika::{Commands, Engine};

    #[test]
    fn runtime_logs_query_filter_clear_and_export() {
        let mut engine = ErikaEngine::default();
        engine.set_runtime_log_level(RuntimeLogLevel::Debug).unwrap();
        assert_eq!(engine.state.runtime_log_level, RuntimeLogLevel::Debug);

        bern::logs::debug!(target: "erika.test", "debug-marker-42");
        bern::logs::warn!(target: "erika.test", "warn-marker-42");
        engine.wake();

        let debug_page = query_snapshot(RuntimeLogLevel::Debug, "marker-42", 100);
        assert!(debug_page.entries.iter().any(|e| e.message.contains("debug-marker-42")));
        assert!(debug_page.entries.iter().any(|e| e.message.contains("warn-marker-42")));
        assert!(debug_page.latest_seq > 0);
        assert!(!debug_page.empty);

        let warn_page = query_snapshot(RuntimeLogLevel::Warn, "marker-42", 100);
        assert!(!warn_page.entries.iter().any(|e| e.message.contains("debug-marker-42")));
        assert!(warn_page.entries.iter().any(|e| e.message.contains("warn-marker-42")));

        let out = std::env::temp_dir().join(format!(
            "erika-runtime-logs-test-{}.log",
            std::process::id()
        ));
        let out_str = out.to_string_lossy().to_string();
        engine
            .export_runtime_logs(out_str, RuntimeLogLevel::Warn, "marker-42".into())
            .unwrap();
        let exported = std::fs::read_to_string(&out).expect("exported runtime log file");
        let _ = std::fs::remove_file(&out);
        assert!(exported.contains("warn-marker-42"));
        assert!(!exported.contains("debug-marker-42"));

        engine.clear_runtime_logs().unwrap();
        let after_clear = query_snapshot(RuntimeLogLevel::Trace, "marker-42", 100);
        assert!(after_clear.empty);

        // Restore default level so sibling tests keep clean defaults.
        engine.set_runtime_log_level(RuntimeLogLevel::Info).unwrap();
    }
}
