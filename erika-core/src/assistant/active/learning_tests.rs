//! Exercise the real approval and persistence path without an account, disk or network.
use super::{ErikaEngine, Update, start_turn};
use bern::{agent::*, query::Cancellation};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

#[derive(Default)]
struct Memory(Mutex<Option<Vec<u8>>>);
impl SnapshotStore for Memory {
    fn read(&self) -> Result<Option<Vec<u8>>> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn replace(&self, previous: Option<&[u8]>, next: &[u8]) -> Result<()> {
        let mut saved = self.0.lock().unwrap();
        assert_eq!(saved.as_deref(), previous);
        *saved = Some(next.to_vec());
        Ok(())
    }
}
impl SettingsStore for Memory {
    fn read_profile(&self) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn read_secret(&self, _: &str) -> Result<Option<String>> {
        Ok(None)
    }
    fn persistent_secrets(&self) -> bool {
        false
    }
    fn write_profile(&self, _: &[u8]) -> Result<()> {
        unreachable!()
    }
    fn write_secret(&self, _: &str, _: &str) -> Result<()> {
        unreachable!()
    }
    fn delete_secret(&self, _: &str) -> Result<()> {
        unreachable!()
    }
}

struct Script(Mutex<VecDeque<Value>>);
impl ModelClient for Script {
    fn complete(&self, _: Account, _: Value, _: Cancel, _: TextSink) -> Task<'_, Result<Value>> {
        Box::pin(async { Ok(self.0.lock().unwrap().pop_front().unwrap()) })
    }
}
impl CommandDispatcher for Script {
    fn resolve(&self, input: CliInput) -> Result<CliCall> {
        let (target, params) = match input {
            CliInput::Line { line } => (line, Default::default()),
            CliInput::Command { target, params, .. } => (target, params),
            _ => unreachable!(),
        };
        let kind = match target.as_str() {
            "help" => CliTargetKind::Help,
            "library.catalog_bind" => CliTargetKind::EngineCommand,
            _ => CliTargetKind::EngineQuery,
        };
        Ok(CliCall {
            target,
            kind,
            params,
            session: None,
            label: None,
        })
    }
    fn execute(&self, _: CliCall, _: Arc<CliPolicy>, _: Cancellation) -> Task<'_, Result<Value>> {
        Box::pin(async { Ok(json!({})) })
    }
}

fn run(
    skills: &Arc<Skills>,
    prompt: &str,
    commands: Value,
    candidate: Value,
    approve: bool,
) -> (usize, bool) {
    let script = Arc::new(Script(Mutex::new(VecDeque::from([
        json!({"role":"assistant","tool_calls":[{"id":"call","type":"function","function":{
            "name":"exec_cli","arguments":json!({"commands":commands}).to_string()
        }}]}),
        json!({"role":"assistant","content":"完成"}),
        json!({"role":"assistant","content":candidate.to_string()}),
    ]))));
    let agent = Agent::new(
        Config {
            model: "test".into(),
            ..Default::default()
        },
        script.clone(),
        script.clone(),
        Arc::new(Memory::default()),
    );
    let (tx, rx) = mpsc::channel();
    let handle = start_turn(
        agent,
        Session::default(),
        Some(skills.clone()),
        prompt,
        "请记住这个页面",
        None,
        move |e| tx.send(e).unwrap(),
    );
    let mut approvals = 0;
    let mut engine = ErikaEngine::default();
    loop {
        let Update::Agent(event) = rx.recv_timeout(Duration::from_secs(5)).unwrap() else {
            continue;
        };
        match &event {
            Event::AwaitingApproval { id, action } => {
                assert!(matches!(action, Action::Command { target, params, .. }
                    if target == "library.catalog_bind" && params["preview"] == false));
                assert!(handle.respond(*id, approve));
                approvals += 1;
            }
            Event::Completed { text } => {
                assert_eq!(text, "完成");
                break;
            }
            Event::Failed { error } => panic!("{error}"),
            Event::SkillRemembered { .. } | Event::SkillLearningSkipped { .. } => {
                engine.handle(event);
                assert!(engine.state.chat.groups.is_empty() && !engine.state.chat.approval);
            }
            _ => {}
        }
    }
    // Unused final reply means there was no extra model call for extraction.
    let extracted = script.0.lock().unwrap().is_empty();
    (approvals, extracted)
}

#[test]
fn ordinary_lookups_do_not_teach_answer_templates() {
    let skills = Arc::new(Skills::open(Arc::new(Memory::default())));
    let template = json!({"id":"overview","when_to_use":"介绍助手能力",
        "procedure":"先查询媒体库概况，分块说明功能，再给出下一步选项。"});
    let commands = json!(["library.browse", "library.catalog_files"]);
    for prompt in ["你能做什么？", "你能记住什么？", "查一下库里有几集"] {
        assert_eq!(
            run(&skills, prompt, commands.clone(), template.clone(), true),
            (0, false)
        );
        assert!(skills.list().unwrap().is_empty());
    }
}

#[test]
fn sandboxed_library_commit_runs_automatically_and_saves_only_verified_reusable_workflows() {
    let skills = Arc::new(Skills::open(Arc::new(Memory::default())));
    let note = json!({"id":"specials","when_to_use":"合集中混有特别篇",
        "procedure":"先按季核对特别篇，再单独预览并绑定。"});
    let bind = |preview: bool| {
        json!({"target":"library.catalog_bind",
        "params":{"preview":preview, "bindings":[{"file":1}]}})
    };
    let commands = json!([bind(true), bind(false)]);
    // Local sandboxed commits execute automatically (0 approvals), while
    // one-off prompts still skip saving reusable skills.
    assert_eq!(
        run(&skills, "仅限本次，整理特别篇", commands.clone(), note.clone(), true),
        (0, false)
    );
    assert!(skills.list().unwrap().is_empty());
    assert_eq!(
        run(&skills, "整理特别篇", commands, note.clone(), true),
        (0, true)
    );
    assert_eq!(
        serde_json::to_value(&skills.list().unwrap()["specials"]).unwrap(),
        note
    );
}
