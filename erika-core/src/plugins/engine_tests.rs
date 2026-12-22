//! Erika plugin integration tests run in Boa through the engine as the app runs them.

use super::*;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

fn write_erika_plugin(parent: &std::path::Path, dir_name: &str, pack: Value, script: &str) -> PathBuf {
    let dir = parent.join(dir_name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("pack.json"), serde_json::to_vec(&pack).unwrap()).unwrap();
    std::fs::write(dir.join("main.js"), script).unwrap();
    dir
}

const ECHO: &str = r#"
const pluginBlockWords = ['剧透', '刷屏/哈{5,}/'];
var pluginUIEntries = [
  { id: 'hello', title: '打招呼' },
  { id: 'loud', title: '大声', enabled: false },
  { id: 'name', title: '名字', textSetting: { hintText: '谁', default: '世界' } },
];
function pluginOnInitialize() {
  storage.set('count', (storage.get('count') || 0) + 1);
}
function pluginHandleUIAction(id) {
  if (id === 'hello') {
    return { type: 'text', title: '你好', content: '你好，' + settings.getText('name') + (settings.getSwitch('loud') ? '！！' : '。') };
  }
  return null;
}
function pluginOnEvent(event) {
  if (event.name === 'play') {
    ui.showSnackBar('开始了');
    danmaku.hide();
  }
}
"#;

/// Plugins install in a folder of the tests' own; no market is read.
fn folder() -> PathBuf {
    static FOLDER: OnceLock<PathBuf> = OnceLock::new();
    FOLDER
        .get_or_init(|| {
            let folder = std::env::temp_dir().join(format!("erika-plugins-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            // SAFETY: set once, before any test reads them.
            unsafe {
                std::env::set_var(store::FOLDER_VARIABLE, &folder);
                std::env::set_var(store::INDEX_VARIABLE, "-");
            }
            folder
        })
        .clone()
}

/// Wake the engine until `done`, as the app's host does when evaluations
/// finish.
fn settle(engine: &mut ErikaEngine, done: impl Fn(&ErikaEngine) -> bool) {
    for _ in 0..1000 {
        engine.plugins_wake();
        if done(engine) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the plugin did not answer");
}

fn row<'a>(engine: &'a ErikaEngine, id: &str) -> Option<&'a Plugin> {
    engine.state.plugins.iter().find(|plugin| plugin.id == id)
}

#[test]
fn an_erika_plugin_runs_end_to_end() {
    let folder = folder();
    let plugin_dir = write_erika_plugin(
        &folder,
        "src-echo",
        json!({
            "id": "test.echo",
            "name": "回声",
            "version": "1.0.0",
            "description": "测试用插件",
            "author": "Erika",
            "category": "danmaku",
            "permissions": ["ui.dialog", "danmaku.modify", "storage"],
            "main": "main.js",
        }),
        ECHO,
    );
    let mut engine = ErikaEngine::default();
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(&plugin_dir))
        .unwrap();
    settle(&mut engine, |engine| {
        row(engine, "test.echo").is_some_and(|p| p.loaded)
    });

    // Imported, turned on and loaded.
    let plugin = row(&engine, "test.echo").unwrap();
    assert!(plugin.installed && plugin.enabled && plugin.has_settings);
    assert!(plugin.unsupported.is_empty(), "{}", plugin.unsupported);
    assert_eq!(plugin.category, PluginCategory::Danmaku);
    assert!(engine.plugins.block_words().contains(&"剧透".to_string()));
    assert_eq!(
        engine.plugins.saved.storage["test.echo"]["count"], "1",
        "pluginOnInitialize ran with its storage"
    );

    // Its settings are seamlessly injected into Settings › Danmaku (category fallback).
    let section = engine
        .state
        .plugin_settings
        .iter()
        .find(|s| s.plugin_id == "test.echo")
        .expect("test.echo section should be injected into plugin_settings");
    assert_eq!(section.page, SettingsPage::Danmaku);
    let kinds: Vec<_> = section.entries.iter().map(|e| e.kind.clone()).collect();
    assert_eq!(
        kinds,
        [
            PluginSettingKind::Action,
            PluginSettingKind::Switch,
            PluginSettingKind::Text
        ]
    );
    assert_eq!(section.entries[2].value, "世界");
    assert_eq!(section.entries[2].prompt, "谁");

    engine
        .plugin_setting_text_command("test.echo".into(), "name".into(), "Erika".into())
        .unwrap();
    engine
        .plugin_setting_toggle_command("test.echo".into(), "loud".into(), true)
        .unwrap();
    engine
        .plugin_setting_action_command("test.echo".into(), "hello".into())
        .unwrap();
    settle(&mut engine, |engine| engine.state.plugin_panel.has_message);
    assert_eq!(engine.state.plugin_panel.message_title, "你好");
    assert_eq!(engine.state.plugin_panel.message, "你好，Erika！！");

    // Events reach it, and what it does comes back.
    assert!(engine.state.preferences.show_danmaku);
    engine.plugin_event("play", json!({}));
    settle(&mut engine, |engine| !engine.state.preferences.show_danmaku);
    assert!(matches!(
        &engine.state.notice,
        Some(Notice::PluginSays { name, message }) if name == "回声" && message == "开始了"
    ));

    // Turned off, it stops and disappears from native settings; uninstalled, its folder goes.
    engine
        .set_plugin_enabled_command("test.echo".into(), false)
        .unwrap();
    assert!(
        engine
            .state
            .plugin_settings
            .iter()
            .all(|s| s.plugin_id != "test.echo")
    );
    assert!(!engine.plugins.block_words().contains(&"剧透".to_string()));
    engine.uninstall_plugin_command("test.echo".into()).unwrap();
    assert!(!folder.join("test.echo").exists());
    assert!(row(&engine, "test.echo").is_none());
    let _ = std::fs::remove_dir_all(&plugin_dir);
}

#[test]
fn plugin_settings_inject_all_kinds_and_route_by_placement() {
    let folder = folder();
    let plugin_dir = folder.join("src-native-settings");
    let _ = std::fs::remove_dir_all(&plugin_dir);
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(
        plugin_dir.join("pack.json"),
        serde_json::to_vec(&json!({
            "id": "test.native_settings",
            "name": "原生设置测试",
            "version": "1.0.0",
            "category": "tools",
            "permissions": ["ui.dialog"],
            "main": "main.js"
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(
        plugin_dir.join("main.js"),
        r#"
var pluginUIEntries = [
  { id: 'menu_only', title: '播放器内开关', placement: 'playerMenu', enabled: true },
  { id: 'auto_dl', title: '自动抓取', placement: 'settings.downloads', enabled: false },
  { id: 'quality', title: '默认画质', target: 'settings.downloads', selectSetting: { default: '1080p', options: [{ value: '720p', label: '720P' }, { value: '1080p', label: '1080P' }] } },
  { id: 'token', title: '接口密钥', placement: 'settings.remote', textSetting: { hintText: '输入密钥', secret: true } },
  { id: 'ping', title: '测试连通' },
];
function pluginHandleUIAction(id) {
  if (id === 'ping') {
    return {
      type: 'text',
      title: '结果',
      content: settings.getText('quality') + ':' + settings.getText('token') + ':' + settings.getSwitch('auto_dl'),
    };
  }
  return null;
}
"#,
    )
    .unwrap();

    let mut engine = ErikaEngine::default();
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(&plugin_dir))
        .unwrap();
    settle(&mut engine, |e| {
        row(e, "test.native_settings").is_some_and(|p| p.loaded)
    });

    // playerMenu entry must stay out of native settings sections.
    assert!(
        engine
            .state
            .plugin_settings
            .iter()
            .flat_map(|s| s.entries.iter())
            .all(|e| e.id != "menu_only")
    );

    let dl = engine
        .state
        .plugin_settings
        .iter()
        .find(|s| s.plugin_id == "test.native_settings" && s.page == SettingsPage::Downloads)
        .expect("downloads section missing");
    assert_eq!(dl.entries.len(), 2);
    assert_eq!(dl.entries[0].kind, PluginSettingKind::Switch);
    assert!(!dl.entries[0].checked);
    assert_eq!(dl.entries[1].kind, PluginSettingKind::Select);
    assert_eq!(dl.entries[1].value, "1080p");
    assert_eq!(dl.entries[1].options.len(), 2);

    let remote = engine
        .state
        .plugin_settings
        .iter()
        .find(|s| s.plugin_id == "test.native_settings" && s.page == SettingsPage::Remote)
        .expect("remote section missing");
    assert_eq!(remote.entries.len(), 1);
    assert_eq!(remote.entries[0].kind, PluginSettingKind::Secret);
    assert_eq!(remote.entries[0].prompt, "输入密钥");

    // Category fallback: Tools -> General.
    let general = engine
        .state
        .plugin_settings
        .iter()
        .find(|s| s.plugin_id == "test.native_settings" && s.page == SettingsPage::General)
        .expect("general fallback section missing");
    assert_eq!(general.entries.len(), 1);
    assert_eq!(general.entries[0].kind, PluginSettingKind::Action);

    // Mutate all setting kinds and trigger Action.
    engine
        .plugin_setting_toggle_command("test.native_settings".into(), "auto_dl".into(), true)
        .unwrap();
    engine
        .plugin_setting_select_command(
            "test.native_settings".into(),
            "quality".into(),
            "720p".into(),
        )
        .unwrap();
    engine
        .plugin_setting_text_command(
            "test.native_settings".into(),
            "token".into(),
            "s3cr3t".into(),
        )
        .unwrap();
    engine
        .plugin_setting_action_command("test.native_settings".into(), "ping".into())
        .unwrap();
    settle(&mut engine, |e| e.state.plugin_panel.has_message);
    assert_eq!(engine.state.plugin_panel.message, "720p:s3cr3t:true");

    engine
        .uninstall_plugin_command("test.native_settings".into())
        .unwrap();
    let _ = std::fs::remove_dir_all(&plugin_dir);
}

/// Every plugin of Erika's real market installs and loads. It reads the
/// network: `cargo test -p erika-core real_market -- --ignored --nocapture`.
#[test]
#[ignore]
fn the_real_market_installs_and_loads() {
    folder();
    let (listings, errors) = store::read_index(store::ERIKA_INDEX)
        .map(|listings| (listings, Vec::<String>::new()))
        .unwrap();
    assert!(errors.is_empty() && !listings.is_empty());
    let mut engine = ErikaEngine::default();
    engine.plugins_wake();
    engine.plugins.listings = listings.clone();
    for listing in &listings {
        engine
            .install_plugin_command(listing.pack.id.clone())
            .unwrap();
    }
    settle(&mut engine, |engine| {
        engine.plugins.busy.is_empty()
            && engine.plugins.installed.len() == listings.len()
            && engine
                .plugins
                .installed
                .iter()
                .all(|p| p.loaded || !p.error.is_empty() || !p.pack.unsupported().is_empty())
    });
    for plugin in &engine.plugins.installed {
        println!(
            "{} {} — {}",
            plugin.pack.id,
            plugin.pack.version,
            if !plugin.pack.unsupported().is_empty() {
                format!("unsupported: {:?}", plugin.pack.unsupported())
            } else if plugin.loaded {
                format!(
                    "loaded, {} entries, {} block words",
                    plugin.entries.len(),
                    plugin.block_words.len()
                )
            } else {
                format!("failed: {}", plugin.error)
            }
        );
    }
}

/// Erika's own plugins install from an index of folders and load:
/// `ERIKA_PLUGINS_REPO=…/erika_plugins cargo test -p erika-core own_plugins -- --ignored --nocapture`.
#[test]
#[ignore]
fn erikas_own_plugins_install_and_load() {
    folder();
    let repo = std::env::var("ERIKA_PLUGINS_REPO").expect("ERIKA_PLUGINS_REPO");
    let listings = store::read_index(&format!("{repo}/plugins.json")).unwrap();
    assert!(
        listings
            .iter()
            .all(|listing| matches!(listing.files, store::Files::Folder(_)))
    );
    let mut engine = ErikaEngine::default();
    engine.plugins_wake();
    engine.plugins.listings = listings.clone();
    for listing in &listings {
        engine
            .install_plugin_command(listing.pack.id.clone())
            .unwrap();
    }
    settle(&mut engine, |engine| {
        engine.plugins.busy.is_empty()
            && listings.iter().all(|listing| {
                engine
                    .plugins
                    .find(&listing.pack.id)
                    .is_some_and(|p| p.loaded || !p.error.is_empty())
            })
    });
    for listing in &listings {
        let plugin = engine.plugins.find(&listing.pack.id).unwrap();
        let row = row(&engine, &listing.pack.id).unwrap();
        println!(
            "{} — loaded {} entries {} image {} error {:?}",
            plugin.pack.id,
            plugin.loaded,
            plugin.entries.len(),
            row.image.is_some(),
            plugin.error
        );
        assert!(plugin.loaded, "{}: {}", plugin.pack.id, plugin.error);
        assert!(row.image.is_some(), "{} shows its icon.png", plugin.pack.id);
    }
    let extended = engine.plugins.extensions();
    println!("{extended:?}");
    assert!(extended.speeds.contains(&5.0) && extended.speeds.contains(&0.25));
    assert!(extended.hex_input && extended.watched_button && extended.quick_select);
    // The automatic offset looks past Netflix's ident and the black after it.
    assert_eq!(extended.opening, 30.0);
    assert_eq!(extended.colors.len(), 9);
    assert!(
        engine
            .state
            .speeds
            .iter()
            .any(|speed| speed.label == "5.0×")
    );
    assert!(
        engine
            .state
            .speeds
            .iter()
            .any(|speed| speed.label == "0.25×")
    );
    assert!(engine.state.download_quick_select);
}

const RESOLVER: &str = r#"
function pluginResolveUrl(input) {
  if (!input.state) {
    if (input.url.indexOf('https://example.com/watch/') !== 0) return null;
    return {
      type: 'select', title: '选集',
      items: [{ id: 'a', title: '第一集' }, { id: 'b', title: '第二集' }],
      preferredId: 'b', state: { step: 'picked' },
    };
  }
  return {
    type: 'play', url: 'https://cdn.example.com/' + input.selectedId + '.mp4',
    title: input.selectedId === 'a' ? '第一集' : '第二集',
    headers: { Referer: 'https://example.com/' },
  };
}
"#;

#[test]
fn a_plugin_resolves_a_link_in_rounds() {
    let folder = folder();
    let plugin_dir = write_erika_plugin(
        &folder,
        "src-resolver",
        json!({
            "id": "test.resolver",
            "name": "解析",
            "version": "1.0.0",
            "category": "tools",
            "permissions": ["url.resolve"],
            "main": "main.js",
        }),
        RESOLVER,
    );
    let mut engine = ErikaEngine::default();
    let kernel = Arc::new(crate::player::tests::FakeKernel::default());
    engine.kernel = Some(kernel.clone());
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(&plugin_dir))
        .unwrap();
    settle(&mut engine, |engine| {
        row(engine, "test.resolver").is_some_and(|p| p.loaded)
    });

    erika::Commands::open_link(&mut engine, "https://example.com/watch/1".into()).unwrap();
    settle(&mut engine, |engine| engine.state.link_choosing);
    assert_eq!(engine.state.link_choice_title, "选集");
    assert_eq!(engine.state.link_choices.len(), 2);
    assert!(engine.state.link_choices[1].preferred);

    engine.link_chosen("a".into());
    settle(&mut engine, |engine| !engine.state.link_resolving);
    assert_eq!(engine.state.title, "第一集");
    assert_eq!(
        kernel.opens.lock().unwrap().as_slice(),
        &[(
            "https://cdn.example.com/a.mp4".into(),
            0.,
            vec![("Referer".into(), "https://example.com/".into())]
        )]
    );

    // Not its link: it plays as it is.
    erika::Commands::open_link(&mut engine, "https://other.example/v/clip.mp4".into()).unwrap();
    settle(&mut engine, |engine| !engine.state.link_resolving);
    assert_eq!(engine.state.title, "clip");
    engine
        .uninstall_plugin_command("test.resolver".into())
        .unwrap();
    let _ = std::fs::remove_dir_all(&plugin_dir);
}

/// A kernel that keeps the comments (and raw payloads) it is given, by track.
#[derive(Default)]
struct Shown {
    texts: Mutex<BTreeMap<String, Vec<String>>>,
    raw: Mutex<BTreeMap<String, String>>,
}

impl crate::kernel::Kernel for Shown {
    fn ready(&self) -> bool {
        true
    }
    fn open(&self, _url: &str, _start: f64) {}
    fn open_with_headers(
        &self,
        _url: &str,
        _start: f64,
        _headers: Vec<(String, String)>,
    ) -> Result<(), String> {
        Ok(())
    }
    fn play(&self) {}
    fn pause(&self) {}
    fn seek(&self, _seconds: f64) {}
    fn set_volume(&self, _volume: f64) {}
    fn set_rate(&self, _rate: f64) {}
    fn select_audio(&self, _id: i64) {}
    fn select_subtitle(&self, _id: Option<i64>) {}
    fn add_subtitle(&self, _url: &str) {}
    fn set_subtitle_scale(&self, _scale: f64) {}
    fn set_subtitle_supersampling(&self, _enabled: bool) {}
    fn set_enhancement(&self, _target: crate::kernel::UpscalerTarget) {}
    fn set_filter(&self, _target: crate::kernel::FilterTarget) {}
    fn set_danmaku(&self, _config: &crate::kernel::DanmakuConfig) {}
    fn add_danmaku(&self, name: &str, contents: &str) -> Result<usize, String> {
        self.raw
            .lock()
            .unwrap()
            .insert(name.to_string(), contents.to_string());
        if let Ok(comments) = serde_json::from_str::<Value>(contents)
            && let Some(list) = comments.as_array()
        {
            let texts: Vec<String> = list
                .iter()
                .filter_map(|c| c.get("content").and_then(Value::as_str).map(String::from))
                .collect();
            let count = texts.len();
            self.texts.lock().unwrap().insert(name.to_string(), texts);
            return Ok(count);
        }
        #[cfg(liberika_kernel)]
        {
            let timeline = liberika::danmaku::DanmakuTimeline::parse_auto(contents)
                .map_err(|e| e.to_string())?;
            let texts: Vec<String> = timeline.items().iter().map(|i| i.text.clone()).collect();
            let count = texts.len();
            self.texts.lock().unwrap().insert(name.to_string(), texts);
            return Ok(count);
        }
        #[cfg(not(liberika_kernel))]
        {
            let count = contents.matches("<d ").count();
            self.texts
                .lock()
                .unwrap()
                .insert(name.to_string(), vec![contents.to_string()]);
            Ok(count)
        }
    }
    fn send_danmaku(&self, _text: &str, _rgb: u32) {}
    fn capture(&self, _path: &std::path::Path, _width: Option<u32>) {}
    fn close(&self) {}
    fn playback(&self) -> crate::kernel::Playback {
        Default::default()
    }
}

const TRIM: &str = r#"
function pluginOnEvent(event) {
  if (event.name !== 'danmakuLoaded') return;
  var kept = event.data.danmaku.filter(function (c) { return c.content !== '哈哈哈'; });
  danmaku.replace({ count: kept.length, comments: kept });
}
"#;

const HIDE: &str = r#"
var pluginBlockWords = ['剧透'];
"#;

#[test]
fn comments_pass_along_the_plugins_and_their_block_lists() {
    let folder = folder();
    let trim_dir = write_erika_plugin(
        &folder,
        "src-trim",
        json!({
            "id": "test.trim",
            "name": "去掉哈哈",
            "version": "1.0.0",
            "category": "danmaku",
            "permissions": ["danmaku.modify"],
            "priority": 10,
            "main": "main.js",
        }),
        TRIM,
    );
    let hide_dir = write_erika_plugin(
        &folder,
        "src-hide",
        json!({
            "id": "test.hide",
            "name": "屏蔽剧透",
            "version": "1.0.0",
            "category": "danmaku",
            "permissions": ["danmaku.modify"],
            "priority": 20,
            "main": "main.js",
        }),
        HIDE,
    );
    let mut engine = ErikaEngine::default();
    let shown = Arc::new(Shown::default());
    engine.kernel = Some(shown.clone());
    engine.state.video = true;
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(&trim_dir))
        .unwrap();
    engine
        .import_plugin_command(MediaSource::file(&hide_dir))
        .unwrap();
    settle(&mut engine, |engine| {
        ["test.trim", "test.hide"]
            .iter()
            .all(|id| row(engine, id).is_some_and(|p| p.loaded))
    });

    let kernel: Arc<dyn crate::kernel::Kernel> = shown.clone();
    let contents = r#"[{"time":1,"content":"好看"},{"time":2,"content":"哈哈哈"},{"time":3,"content":"前方剧透"}]"#;
    // The block list hides at once; the plugin's turn follows.
    assert_eq!(
        engine.load_danmaku(&kernel, "弹弹play", contents).unwrap(),
        2
    );
    settle(&mut engine, |_| {
        shown.texts.lock().unwrap()["弹弹play"] == ["好看"]
    });

    // Turned off, what it took out comes back.
    engine
        .set_plugin_enabled_command("test.trim".into(), false)
        .unwrap();
    assert_eq!(shown.texts.lock().unwrap()["弹弹play"], ["好看", "哈哈哈"]);
    for id in ["test.trim", "test.hide"] {
        engine.uninstall_plugin_command(id.into()).unwrap();
    }
    assert_eq!(shown.texts.lock().unwrap()["弹弹play"].len(), 3);
    let _ = std::fs::remove_dir_all(&trim_dir);
    let _ = std::fs::remove_dir_all(&hide_dir);
}

const OVERLAY: &str = r#"
var pluginUIEntries = [
  { id: 'show', title: '显示', enabled: true, placement: 'playerMenu' },
  { id: 'color', title: '颜色', colorSetting: { default: 'red' }, placement: 'playerMenu' },
  { id: 'about', title: '关于' },
];
function apply() {
  var color = settings.getSwitch('show', true) ? settings.getText('color', 'red') : null;
  extend.progressStrip(color);
  extend.danmakuDensity(color);
}
function pluginOnInitialize() { apply(); }
function pluginHandleUIAction(id) { apply(); return null; }
"#;

#[test]
fn a_plugin_puts_its_settings_in_playback_settings_and_draws_on_the_picture() {
    let folder = folder();
    let plugin_dir = write_erika_plugin(
        &folder,
        "src-overlay",
        json!({
            "id": "test.overlay",
            "name": "画面叠加",
            "version": "1.0.0",
            "category": "appearance",
            "permissions": ["player.overlay"],
            "main": "main.js",
        }),
        OVERLAY,
    );
    let mut engine = ErikaEngine::default();
    let shown = Arc::new(Shown::default());
    engine.kernel = Some(shown.clone());
    engine.state.video = true;
    engine.state.duration = 10.0;
    engine.state.progress = 0.5;
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(&plugin_dir))
        .unwrap();
    settle(&mut engine, |engine| {
        !engine.state.player.progress_strip.is_empty()
    });

    // `playerMenu` routes two settings to playback settings; the third stays on native settings.
    let menu = &engine.state.player.plugin_menu;
    assert_eq!(menu.len(), 2);
    assert_eq!(
        (menu[0].kind.clone(), menu[0].on),
        (PluginEntryKind::Switch, true)
    );
    assert_eq!(
        (menu[1].kind.clone(), menu[1].color.clone()),
        (PluginEntryKind::Color, PluginColor::Red)
    );
    assert!(row(&engine, "test.overlay").unwrap().has_settings);
    assert_eq!(engine.state.player.progress_strip_color, PluginColor::Red);
    assert_eq!(engine.state.player.progress_strip[200], 1.0);
    assert_eq!(engine.state.player.progress_strip[201], 0.0);

    // The comments shown make the density chart.
    let kernel: Arc<dyn crate::kernel::Kernel> = shown.clone();
    let contents = r#"[{"time":1.5,"content":"好看"},{"time":1.6,"content":"好看"},{"time":8.5,"content":"再见"}]"#;
    engine.load_danmaku(&kernel, "弹弹play", contents).unwrap();
    assert_eq!(engine.state.player.danmaku_density.len(), 10);
    assert_eq!(engine.state.player.danmaku_density[1], 1.0);

    // The menu's choices reach the plugin, which draws accordingly.
    engine
        .set_plugin_menu_color_command("test.overlay".into(), "color".into(), PluginColor::Green)
        .unwrap();
    settle(&mut engine, |engine| {
        engine.state.player.danmaku_density_color == PluginColor::Green
    });
    assert_eq!(engine.state.player.plugin_menu[1].color, PluginColor::Green);
    engine
        .set_plugin_menu_switch_command("test.overlay".into(), "show".into(), false)
        .unwrap();
    settle(&mut engine, |engine| {
        engine.state.player.progress_strip.is_empty()
    });
    assert!(engine.state.player.danmaku_density.is_empty());
    assert!(!engine.state.player.plugin_menu[0].on);
    assert!(
        engine
            .set_plugin_menu_switch_command("test.overlay".into(), "about".into(), true)
            .is_err()
    );

    engine
        .uninstall_plugin_command("test.overlay".into())
        .unwrap();
    assert!(engine.state.player.plugin_menu.is_empty());
    assert!(!engine.state.player.plugin_menu_shown);
    let _ = std::fs::remove_dir_all(&plugin_dir);
}

#[test]
fn separate_overlay_plugins_keep_their_progress_density_and_settings() {
    let folder = folder();
    let mut dirs = Vec::new();
    for (id, extend, color) in [
        ("test.strip", "progressStrip", "green"),
        ("test.density", "danmakuDensity", "red"),
    ] {
        let script = format!(
            r#"
var pluginUIEntries = [
  {{ id: 'show', title: '显示', enabled: true, placement: 'playerMenu' }},
];
function apply() {{ extend.{extend}(settings.getSwitch('show', true) ? '{color}' : null); }}
function pluginOnInitialize() {{ apply(); }}
function pluginHandleUIAction(id) {{ apply(); return null; }}
"#
        );
        let dir = write_erika_plugin(
            &folder,
            &format!("src-{id}"),
            json!({
                "id": id,
                "name": id,
                "version": "1.0.0",
                "category": "appearance",
                "permissions": ["player.overlay"],
                "main": "main.js",
            }),
            &script,
        );
        dirs.push(dir);
    }
    let mut engine = ErikaEngine::default();
    let shown = Arc::new(Shown::default());
    engine.kernel = Some(shown.clone());
    engine.state.video = true;
    engine.state.duration = 10.0;
    engine.state.progress = 0.5;
    engine.plugins_wake();
    for dir in &dirs {
        engine
            .import_plugin_command(MediaSource::file(dir))
            .unwrap();
    }
    settle(&mut engine, |engine| {
        engine.state.player.plugin_menu.len() == 2
            && engine.plugins.extensions().density == Some(PluginColor::Red)
            && engine.state.player.progress_strip_color == PluginColor::Green
    });
    let kernel: Arc<dyn crate::kernel::Kernel> = shown;
    engine
        .load_danmaku(&kernel, "本地", r#"[{"time":1.5,"content":"好看"}]"#)
        .unwrap();
    assert!(engine.state.player.progress_strip_shown);
    assert!(engine.state.player.danmaku_density_shown);
    assert_eq!(
        engine.state.player.progress_strip,
        super::overlays::strip(0.5)
    );
    assert_eq!(engine.state.player.plugin_menu[0].id, "show");
    assert_eq!(engine.state.player.plugin_menu[1].id, "show");
    assert_ne!(
        engine.state.player.plugin_menu[0].key,
        engine.state.player.plugin_menu[1].key
    );
    assert!(engine.state.player.plugin_menu_shown);

    engine
        .set_plugin_menu_switch_command("test.density".into(), "show".into(), false)
        .unwrap();
    settle(&mut engine, |engine| {
        !engine.state.player.danmaku_density_shown
    });
    assert!(engine.state.player.progress_strip_shown);
    engine.state.progress = 0.75;
    engine.refresh_progress_strip();
    assert_eq!(
        engine.state.player.progress_strip,
        super::overlays::strip(0.75)
    );

    engine
        .set_plugin_menu_switch_command("test.density".into(), "show".into(), true)
        .unwrap();
    settle(&mut engine, |engine| {
        engine.state.player.danmaku_density_shown
    });
    engine
        .set_plugin_menu_switch_command("test.strip".into(), "show".into(), false)
        .unwrap();
    settle(&mut engine, |engine| {
        !engine.state.player.progress_strip_shown
    });
    assert!(engine.state.player.danmaku_density_shown);
    engine
        .uninstall_plugin_command("test.strip".into())
        .unwrap();
    assert_eq!(engine.state.player.plugin_menu.len(), 1);
    assert!(engine.state.player.danmaku_density_shown);
    engine
        .uninstall_plugin_command("test.density".into())
        .unwrap();
    for dir in dirs {
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn plugin_resource_search_and_agent_tools_bridge_end_to_end() {
    let root = folder();
    let plugin_dir = root.join("src-resource-tools");
    let _ = std::fs::remove_dir_all(&plugin_dir);
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(
        plugin_dir.join("pack.json"),
        serde_json::to_string(&json!({
            "id": "test.resource_tools",
            "name": "资源与工具测试插件",
            "version": "1.0.0",
            "category": "tools",
            "permissions": ["network"],
            "main": "main.js",
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(
        plugin_dir.join("main.js"),
        r#"
function pluginOnInitialize() {
  extend.resourceSearch({
    title: '番剧资源',
    sources: [
      { id: 'mikan', name: '蜜柑计划' },
      { id: 'dmhy', name: '动漫花园' },
    ],
  });
  extend.agentTools([
    {
      name: 'search_magnet',
      description: '按关键词搜索番剧磁力链接',
      parameters: {
        type: 'object',
        properties: { keyword: { type: 'string' } },
        required: ['keyword'],
      },
    },
  ]);
}
async function pluginSearchResources({ query, source, page }) {
  return {
    items: [
      {
        id: 'r1',
        title: '[LoliHouse] ' + query + ' - 01',
        magnet: 'magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567',
        size: '420 MB',
        date: '2026-12-13',
        fansub: 'LoliHouse',
        source: source || 'mikan',
      },
    ],
  };
}
async function pluginInvokeTool(name, args) {
  if (name === 'search_magnet') {
    return { ok: true, keyword: args.keyword, count: 1 };
  }
  throw new Error('unsupported tool ' + name);
}
"#,
    )
    .unwrap();

    let mut engine = ErikaEngine::default();
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(&plugin_dir))
        .unwrap();
    settle(&mut engine, |engine| {
        row(engine, "test.resource_tools").is_some_and(|p| p.loaded)
            && engine.state.has_resource_search
    });

    // 1. Resource search registration & async hook execution.
    assert_eq!(engine.state.resource_search_sources.len(), 2);
    assert_eq!(engine.state.resource_search_sources[0].id, "mikan");
    assert_eq!(engine.state.resource_search_sources[1].id, "dmhy");

    engine.open_resource_search_command().unwrap();
    assert!(engine.state.resource_search.open);
    engine
        .search_resources_command("芙莉莲".into(), "mikan".into())
        .unwrap();
    settle(&mut engine, |engine| {
        !engine.state.resource_search.searching && engine.state.resource_search.has_items
    });
    assert_eq!(engine.state.resource_search.items.len(), 1);
    let item = &engine.state.resource_search.items[0];
    assert_eq!(item.title, "[LoliHouse] 芙莉莲 - 01");
    assert_eq!(item.source, "mikan");
    assert_eq!(item.fansub, "LoliHouse");
    assert_eq!(item.size, "420 MB");
    assert_eq!(item.meta, "mikan · LoliHouse · 420 MB · 2026-12-13");

    // 2. Agent tools listing, context hint, and invocation.
    let tools: Vec<Value> = serde_json::from_str(&engine.plugin_tools_json()).unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["plugin_id"], "test.resource_tools");
    assert_eq!(tools[0]["name"], "search_magnet");
    #[cfg(feature = "bern-agent")]
    {
        let hint = engine.plugin_tools_context_hint().unwrap();
        assert!(hint.contains("erika.call_plugin_tool"));
        assert!(hint.contains("search_magnet"));
    }

    let out_raw = engine
        .call_plugin_tool_command(
            "test.resource_tools".into(),
            "search_magnet".into(),
            r#"{"keyword":"芙莉莲"}"#.into(),
        )
        .unwrap();
    let out: Value = serde_json::from_str(&out_raw).unwrap();
    assert_eq!(out["ok"], true);
    assert_eq!(out["keyword"], "芙莉莲");
    assert_eq!(out["count"], 1);

    // Unknown tool fails cleanly with unknown_tool.
    assert_eq!(
        engine
            .call_plugin_tool_command("test.resource_tools".into(), "missing".into(), "{}".into())
            .unwrap_err()
            .code,
        "unknown_tool"
    );

    // Disabling plugin clears resource search and agent tools.
    engine
        .set_plugin_enabled_command("test.resource_tools".into(), false)
        .unwrap();
    assert!(!engine.state.has_resource_search);
    assert!(!engine.state.resource_search.open);
    assert_eq!(engine.plugin_tools_json(), "[]");
    #[cfg(feature = "bern-agent")]
    assert!(engine.plugin_tools_context_hint().is_none());

    engine
        .uninstall_plugin_command("test.resource_tools".into())
        .unwrap();
    let _ = std::fs::remove_dir_all(&plugin_dir);
}

#[test]
fn cold_start_keeps_playback_and_passive_plugins_dormant_and_recycles_after_playback() {
    let folder = folder();
    let suggest_dir = std::env::temp_dir().join(format!(
        "erika-lazy-suggest-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&suggest_dir).unwrap();

    // Create 3 installed plugins directly in the plugins folder (simulating a
    // pre-existing cold start like bern-pc without any prior plugins.cache.v1).
    let playback_dir = folder.join("test.lazy_playback");
    std::fs::create_dir_all(&playback_dir).unwrap();
    std::fs::write(
        playback_dir.join("pack.json"),
        serde_json::to_vec(&json!({
            "id": "test.lazy_playback",
            "name": "懒加载播放插件",
            "version": "1.0.0",
            "category": "danmaku",
            "permissions": ["danmaku.modify", "player.control"],
            "main": "main.js"
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(
        playback_dir.join("main.js"),
        r#"
var pluginUIEntries = [{ id: 'offset', title: '偏移', textSetting: { default: '0' } }];
function pluginOnInitialize() {
    extend.speeds([0.5, 1.0, 2.0, 4.0]);
    extend.danmakuHexInput(true);
}
"#,
    )
    .unwrap();

    let watched_dir = folder.join("test.lazy_watched");
    std::fs::create_dir_all(&watched_dir).unwrap();
    std::fs::write(
        watched_dir.join("pack.json"),
        serde_json::to_vec(&json!({
            "id": "test.lazy_watched",
            "name": "标记已看按钮",
            "version": "1.0.0",
            "category": "tools",
            "permissions": ["library.write"],
            "main": "main.js"
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(
        watched_dir.join("main.js"),
        "function pluginOnInitialize() { extend.episodeWatchedButton(true); }\n",
    )
    .unwrap();

    let download_dir = folder.join("test.lazy_download");
    std::fs::create_dir_all(&download_dir).unwrap();
    std::fs::write(
        download_dir.join("pack.json"),
        serde_json::to_vec(&json!({
            "id": "test.lazy_download",
            "name": "下载快速选目录",
            "version": "1.0.0",
            "category": "tools",
            "permissions": ["library.read"],
            "main": "main.js"
        }))
        .unwrap(),
    )
    .unwrap();
    let escaped_dir = suggest_dir
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('\'', "\\'");
    std::fs::write(
        download_dir.join("main.js"),
        format!(
            r#"
function pluginOnInitialize() {{ extend.downloadQuickSelect(true); }}
function pluginDownloadSuggestions(torrent) {{
    return [{{ title: '建议目录', folder: '{escaped_dir}' }}];
}}
"#
        ),
    )
    .unwrap();

    // Persist enabled list into an in-memory DB before cold-start scan.
    let db = erika_store::Db::in_memory();
    let saved = Saved {
        enabled: vec![
            "test.lazy_playback".into(),
            "test.lazy_watched".into(),
            "test.lazy_download".into(),
        ],
        ..Default::default()
    };
    saved.save(&db);

    let mut engine = ErikaEngine::default();
    engine.db = db;
    engine.plugins = Plugins::default();
    engine.state.features.plugins = true;
    engine.plugins_wake();
    settle(&mut engine, |e| !e.plugins.scanning);

    // 1. Cold start created ZERO Boa JS contexts while still projecting passive UI state!
    assert!(
        engine.plugins.runtimes.is_empty(),
        "cold start must not eagerly create Boa contexts for playback/passive plugins: {:?}",
        engine.plugins.runtimes.keys().collect::<Vec<_>>()
    );
    assert!(engine.plugins.waiting.is_empty());
    assert!(engine.plugins.extensions().watched_button);
    assert!(engine.state.download_quick_select);
    assert!(row(&engine, "test.lazy_playback").unwrap().has_settings);
    assert!(!row(&engine, "test.lazy_watched").unwrap().has_settings);

    // 2. Starting playback lazily boots ONLY the playback plugin.
    engine.ensure_playback_plugins();
    settle(&mut engine, |e| {
        e.plugins
            .find("test.lazy_playback")
            .is_some_and(|p| p.loaded)
    });
    assert_eq!(engine.plugins.runtimes.len(), 1);
    assert!(engine.plugins.runtimes.contains_key("test.lazy_playback"));
    assert!(engine.plugins.extensions().hex_input);
    assert!(engine.plugins.extensions().speeds.contains(&4.0));
    assert!(engine.plugins.cache.contains_key("test.lazy_playback"));

    // 3. Closing the player recycles the playback-only Boa context back to 0!
    use erika_protocol::erika::Commands as _;
    engine.close_player().unwrap();
    assert!(
        engine.plugins.runtimes.is_empty(),
        "close_player must recycle playback-only Boa runtimes"
    );
    assert!(row(&engine, "test.lazy_playback").unwrap().has_settings);

    // 4. Native settings stay projected from cache after recycle, and editing a setting lazily boots ONLY that plugin.
    assert!(
        engine
            .state
            .plugin_settings
            .iter()
            .any(|s| s.plugin_id == "test.lazy_playback" && s.page == SettingsPage::Danmaku)
    );
    engine
        .plugin_setting_text_command("test.lazy_playback".into(), "offset".into(), "1.5".into())
        .unwrap();
    settle(&mut engine, |e| {
        e.plugins
            .find("test.lazy_playback")
            .is_some_and(|p| p.loaded)
    });
    assert_eq!(engine.plugins.runtimes.len(), 1);
    assert!(engine.plugins.runtimes.contains_key("test.lazy_playback"));

    // 5. Download folder suggestion lazily boots ONLY the download plugin.
    engine.suggest_download_folders("Frieren - 01.mkv");
    settle(&mut engine, |e| e.state.has_download_suggestions);
    assert!(engine.plugins.runtimes.contains_key("test.lazy_download"));
    assert!(!engine.plugins.runtimes.contains_key("test.lazy_watched"));
    assert_eq!(engine.state.download_suggestions.len(), 1);
    assert_eq!(engine.state.download_suggestions[0].title, "建议目录");

    // Clean up test folders.
    let _ = std::fs::remove_dir_all(&playback_dir);
    let _ = std::fs::remove_dir_all(&watched_dir);
    let _ = std::fs::remove_dir_all(&download_dir);
    let _ = std::fs::remove_dir_all(&suggest_dir);
}

#[test]
fn url_resolve_mounts_raw_deflate_danmaku_url_and_inline_xml() {
    use flate2::{Compression, write::DeflateEncoder};
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let xml = r#"<?xml version="1.0" encoding="UTF-8"?><i><d p="12.5,1,25,16777215,1700000000,0,0,1">哔哩弹幕</d></i>"#;
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(xml.as_bytes()).unwrap();
    let deflated = encoder.finish().unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let danmaku_url = format!("http://{}/12345.xml", listener.local_addr().unwrap());
    let server_body = deflated.clone();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut req = Vec::new();
        let mut byte = [0u8; 1];
        while !req.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).unwrap();
            req.push(byte[0]);
        }
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Encoding: deflate\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            server_body.len()
        );
        stream.write_all(header.as_bytes()).unwrap();
        stream.write_all(&server_body).unwrap();
        String::from_utf8_lossy(&req).into_owned()
    });

    let folder = folder();
    let script = format!(
        r#"
function pluginResolveUrl(input) {{
  if (input.url === 'https://www.bilibili.com/video/BV1test') {{
    return {{
      type: 'play',
      url: 'https://cdn.example.com/bili.mp4',
      title: 'B站测试',
      danmakuUrl: {danmaku_url},
      danmakuHeaders: {{ Referer: 'https://www.bilibili.com/' }},
      danmakuName: '哔哩哔哩弹幕',
    }};
  }}
  if (input.url === 'https://www.bilibili.com/video/BV1inline') {{
    return {{
      type: 'play',
      url: 'https://cdn.example.com/inline.mp4',
      title: '内联弹幕测试',
      danmakuXml: '<?xml version="1.0" encoding="UTF-8"?><i><d p="3.0,1,25,16777215,1700000000,0,0,1">内联弹幕</d></i>',
      danmakuName: '内联轨道',
    }};
  }}
  return null;
}}
"#,
        danmaku_url = json!(danmaku_url)
    );
    let plugin_dir = write_erika_plugin(
        &folder,
        "src-bili-dm",
        json!({
            "id": "test.bili_dm",
            "name": "B站弹幕解析测试",
            "version": "1.0.0",
            "category": "tools",
            "permissions": ["url.resolve"],
            "main": "main.js",
        }),
        &script,
    );
    let mut engine = ErikaEngine::default();
    let shown = Arc::new(Shown::default());
    engine.kernel = Some(shown.clone());
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(&plugin_dir))
        .unwrap();
    settle(&mut engine, |e| {
        row(e, "test.bili_dm").is_some_and(|p| p.loaded)
    });

    // 1. Raw deflate danmakuUrl
    erika::Commands::open_link(&mut engine, "https://www.bilibili.com/video/BV1test".into())
        .unwrap();
    settle(&mut engine, |_| {
        shown
            .texts
            .lock()
            .unwrap()
            .get("哔哩哔哩弹幕")
            .is_some_and(|list| list == &["哔哩弹幕"])
    });
    let req_text = server.join().unwrap();
    assert!(
        req_text
            .to_ascii_lowercase()
            .contains("referer: https://www.bilibili.com/"),
        "{req_text}"
    );

    // Stale revision cannot overwrite new session's danmaku
    let old_rev = engine.match_revision;
    erika::Commands::open_link(&mut engine, "https://www.bilibili.com/video/BV1inline".into())
        .unwrap();
    settle(&mut engine, |_| {
        shown
            .texts
            .lock()
            .unwrap()
            .get("内联轨道")
            .is_some_and(|list| list == &["内联弹幕"])
    });
    assert_ne!(engine.match_revision, old_rev);
    engine.resolved_danmaku_fetched(
        old_rev,
        "串轨弹幕".into(),
        Ok(xml.to_string()),
    );
    assert!(!shown.texts.lock().unwrap().contains_key("串轨弹幕"));

    engine
        .uninstall_plugin_command("test.bili_dm".into())
        .unwrap();
    let _ = std::fs::remove_dir_all(&plugin_dir);
}

#[test]
fn danmaku_add_track_mounts_xml_and_comment_array() {
    let folder = folder();
    let plugin_dir = write_erika_plugin(
        &folder,
        "src-add-track",
        json!({
            "id": "test.add_track",
            "name": "弹幕加轨测试",
            "version": "1.0.0",
            "category": "danmaku",
            "permissions": ["danmaku.modify"],
            "main": "main.js",
        }),
        r#"
var pluginUIEntries = [
  { id: 'mount_xml', title: '挂载XML' },
  { id: 'mount_arr', title: '挂载数组' },
];
function pluginHandleUIAction(id) {
  if (id === 'mount_xml') {
    danmaku.addTrack('XML轨道', '<?xml version="1.0" encoding="UTF-8"?><i><d p="5.0,1,25,16777215,1700000000,0,0,1">来自XML</d></i>');
  } else if (id === 'mount_arr') {
    danmaku.addTrack('数组轨道', [{ time: 8.0, content: '来自数组', type: 'top', color: '#FF0000' }]);
  }
  return null;
}
"#,
    );
    let mut engine = ErikaEngine::default();
    let shown = Arc::new(Shown::default());
    engine.kernel = Some(shown.clone());
    engine.state.video = true;
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(&plugin_dir))
        .unwrap();
    settle(&mut engine, |e| {
        row(e, "test.add_track").is_some_and(|p| p.loaded)
    });

    engine
        .plugin_setting_action_command("test.add_track".into(), "mount_xml".into())
        .unwrap();
    settle(&mut engine, |_| {
        shown
            .texts
            .lock()
            .unwrap()
            .get("XML轨道")
            .is_some_and(|list| list == &["来自XML"])
    });

    engine
        .plugin_setting_action_command("test.add_track".into(), "mount_arr".into())
        .unwrap();
    settle(&mut engine, |_| {
        shown
            .texts
            .lock()
            .unwrap()
            .get("数组轨道")
            .is_some_and(|list| list == &["来自数组"])
    });

    engine
        .uninstall_plugin_command("test.add_track".into())
        .unwrap();
    let _ = std::fs::remove_dir_all(&plugin_dir);
}

#[test]
fn js_danmaku_engine_registers_renders_mode7_and_switches_losslessly() {
    let folder = folder();
    let plugin_dir = write_erika_plugin(
        &folder,
        "src-js-engine",
        json!({
            "id": "test.js_danmaku",
            "name": "JavaScript 弹幕引擎",
            "version": "1.0.0",
            "category": "danmaku",
            "permissions": ["danmaku.renderer", "storage"],
            "main": "main.js",
        }),
        r#"
var pluginUIEntries = [
  { id: 'y_offset', title: '纵向偏移', textSetting: { default: '12' } },
];
function pluginOnInitialize() {
  extend.danmakuEngine({ id: 'titan', name: 'Titan JS 弹幕引擎' });
}
function pluginHandleUIAction(id) {
  return null;
}
function pluginRenderDanmaku(input) {
  storage.set('lastInput', {
    engineId: input.engineId,
    viewport: input.viewport,
    count: input.items.length,
    fontSize: input.settings.fontSize,
  });
  var yOffset = Number(settings.getText('y_offset', '12')) || 12;
  return {
    items: input.items.map(function (item, idx) {
      return {
        time: item.time,
        text: item.content,
        x1: 862,
        y1: yOffset + idx * 28,
        x2: -180,
        y2: yOffset + idx * 28,
        duration: 5.2,
        fontSize: item.fontSize || 25,
        color: 16777215,
        alphaFrom: 0.9,
        alphaTo: 0.9,
      };
    }),
  };
}
"#,
    );

    let mut engine = ErikaEngine::default();
    let shown = Arc::new(Shown::default());
    engine.kernel = Some(shown.clone());
    engine.state.video = true;
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(&plugin_dir))
        .unwrap();
    settle(&mut engine, |e| {
        row(e, "test.js_danmaku").is_some_and(|p| p.loaded) && e.state.has_danmaku_engines
    });

    assert_eq!(engine.state.danmaku_engines.len(), 2);
    assert_eq!(engine.state.danmaku_engines[0].id, "");
    assert_eq!(engine.state.danmaku_engines[1].id, "test.js_danmaku:titan");
    assert_eq!(engine.state.danmaku_engines[1].name, "Titan JS 弹幕引擎");

    // Load comments under built-in native engine first.
    let kernel: Arc<dyn crate::kernel::Kernel> = shown.clone();
    let contents = r##"[{"time":12.5,"content":"弹幕文本 <A&B>","type":"scroll","color":"#FFFFFF"}]"##;
    engine.load_danmaku(&kernel, "测试轨道", contents).unwrap();
    assert!(shown.raw.lock().unwrap()["测试轨道"].starts_with('['));

    // Switch to JS danmaku engine -> produces liberika Mode 7 XML.
    erika::Commands::set_danmaku_engine(&mut engine, "test.js_danmaku:titan".into()).unwrap();
    settle(&mut engine, |_| {
        shown
            .raw
            .lock()
            .unwrap()
            .get("测试轨道")
            .is_some_and(|raw| raw.contains(",7,"))
    });

    let last_input: Value =
        serde_json::from_str(&engine.plugins.saved.storage["test.js_danmaku"]["lastInput"])
            .unwrap();
    assert_eq!(last_input["engineId"], "titan");
    assert_eq!(last_input["viewport"], json!({ "width": 862, "height": 568 }));
    assert_eq!(last_input["count"], 1);

    let mode7_xml = shown.raw.lock().unwrap()["测试轨道"].clone();
    #[cfg(liberika_kernel)]
    {
        let timeline = liberika::danmaku::DanmakuTimeline::from_bilibili_xml(&mode7_xml).unwrap();
        assert_eq!(timeline.len(), 1);
        let item = &timeline.items()[0];
        assert_eq!(item.mode, liberika::danmaku::DanmakuMode::Special);
        assert_eq!(item.text, "弹幕文本 <A&B>");
        let special = item.special.as_ref().expect("mode 7 special payload");
        assert!((special.x1 - 862.0).abs() < 1e-6);
        assert!((special.y1 - 12.0).abs() < 1e-6);
        assert!((special.x2 - (-180.0)).abs() < 1e-6);
        assert!((special.y2 - 12.0).abs() < 1e-6);
        assert!((special.duration_seconds - 5.2).abs() < 1e-6);
        assert!((special.alpha_from - 0.9).abs() < 1e-3);
        assert!((special.alpha_to - 0.9).abs() < 1e-3);
        assert_eq!(special.source_date, 1_700_000_000);
    }

    // Modifying plugin setting re-renders Mode 7 coordinates automatically.
    engine
        .plugin_setting_text_command("test.js_danmaku".into(), "y_offset".into(), "48".into())
        .unwrap();
    settle(&mut engine, |_| {
        shown
            .raw
            .lock()
            .unwrap()
            .get("测试轨道")
            .is_some_and(|raw| raw.contains("[862,48,") || raw.contains("[862.0,48.0,"))
    });

    // Switching back to built-in native engine restores original JSON losslessly.
    erika::Commands::set_danmaku_engine(&mut engine, String::new()).unwrap();
    assert!(shown.raw.lock().unwrap()["测试轨道"].starts_with('['));
    assert_eq!(shown.texts.lock().unwrap()["测试轨道"], ["弹幕文本 <A&B>"]);

    // Re-select JS engine, then disable plugin -> auto-fallback to native `""`.
    erika::Commands::set_danmaku_engine(&mut engine, "test.js_danmaku:titan".into()).unwrap();
    settle(&mut engine, |_| {
        shown
            .raw
            .lock()
            .unwrap()
            .get("测试轨道")
            .is_some_and(|raw| raw.contains(",7,"))
    });
    engine
        .set_plugin_enabled_command("test.js_danmaku".into(), false)
        .unwrap();
    assert_eq!(engine.state.danmaku_engine, "");
    assert!(!engine.state.has_danmaku_engines);
    assert!(shown.raw.lock().unwrap()["测试轨道"].starts_with('['));

    engine
        .uninstall_plugin_command("test.js_danmaku".into())
        .unwrap();
    let _ = std::fs::remove_dir_all(&plugin_dir);
}

#[test]
fn external_script_loads_with_sha256_verification_and_async_danmaku_render() {
    use sha2::{Digest, Sha256};

    let bundle_src = "globalThis.__externalLayout = function(items) { return items.map(function(it) { return { time: it.time, text: it.content, x1: 862, y1: 64, x2: -140, y2: 64, duration: 4.5, fontSize: 25, color: 16777215 }; }); };";
    let bundle_sha = format!("{:x}", Sha256::digest(bundle_src.as_bytes()));

    let folder = folder();
    let plugin_dir = write_erika_plugin(
        &folder,
        "src-ext-engine",
        json!({
            "id": "test.ext_danmaku",
            "name": "外部脚本弹幕引擎",
            "version": "1.0.0",
            "category": "danmaku",
            "permissions": ["danmaku.renderer", "script.external"],
            "main": "main.js",
            "requires": [
                {
                    "id": "mock-engine",
                    "url": "https://127.0.0.1/unreachable-mock-engine.js",
                    "sha256": bundle_sha,
                }
            ]
        }),
        r#"
function pluginOnInitialize() {
  extend.danmakuEngine({ id: 'mock', name: 'Mock 外部引擎' });
}
async function pluginRenderDanmaku(input) {
  await external.load('mock-engine');
  // Second load should be idempotent.
  await external.load('mock-engine');
  return { items: globalThis.__externalLayout(input.items || []) };
}
"#,
    );

    let mut engine = ErikaEngine::default();
    let shown = Arc::new(Shown::default());
    let kernel: Arc<dyn crate::kernel::Kernel> = shown.clone();
    engine.kernel = Some(kernel.clone());
    engine.state.video = true;
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(&plugin_dir))
        .unwrap();
    settle(&mut engine, |e| {
        row(e, "test.ext_danmaku").is_some_and(|p| p.loaded) && e.state.has_danmaku_engines
    });
    let installed_requires = folder.join("test.ext_danmaku").join("requires");
    std::fs::create_dir_all(&installed_requires).unwrap();
    std::fs::write(installed_requires.join("mock-engine.js"), bundle_src).unwrap();

    engine
        .load_danmaku(
            &kernel,
            "外挂轨道",
            r##"[{"time":2.5,"content":"异步外部引擎弹幕","type":"scroll","color":"#FFFFFF"}]"##,
        )
        .unwrap();
    erika::Commands::set_danmaku_engine(&mut engine, "test.ext_danmaku:mock".into()).unwrap();
    settle(&mut engine, |_| {
        shown
            .raw
            .lock()
            .unwrap()
            .get("外挂轨道")
            .is_some_and(|raw| raw.contains(",7,") && raw.contains("异步外部引擎弹幕"))
    });
    let xml = shown.raw.lock().unwrap()["外挂轨道"].clone();
    assert!(xml.contains("[862,64,") || xml.contains("[862.0,64.0,"));

    // Tampered cache file must be rejected (cannot pass SHA-256 check).
    let req = super::pack::PackRequire {
        id: "mock-engine".into(),
        url: "https://127.0.0.1:1/never-reachable.js".into(),
        sha256: bundle_sha,
    };
    std::fs::write(installed_requires.join("mock-engine.js"), "tampered()").unwrap();
    let tampered = super::store::load_verified_external(&folder.join("test.ext_danmaku"), &req);
    assert!(tampered.is_err());
    assert!(!installed_requires.join("mock-engine.js").exists());

    engine
        .uninstall_plugin_command("test.ext_danmaku".into())
        .unwrap();
    let _ = std::fs::remove_dir_all(&plugin_dir);
}

#[test]
fn async_lifecycle_and_non_dialog_results_never_open_empty_modal() {
    let folder = folder();
    let plugin_dir = write_erika_plugin(
        &folder,
        "src-async-init-silent",
        json!({
            "id": "test.async_init_silent",
            "name": "局域网助手互联",
            "version": "2.0.0",
            "category": "tools",
            "permissions": ["storage"],
            "main": "main.js",
        }),
        r#"
var pluginUIEntries = [
  { id: 'raw_json', title: '返回状态JSON' },
  { id: 'empty_text', title: '返回空文本' },
  { id: 'async_text', title: '返回异步文本' },
];
async function pluginOnInitialize() {
  storage.set('init_done', 1);
  return JSON.stringify({ bridge_enabled: true, server_enabled: false });
}
async function pluginOnEvent(event) {
  storage.set('event_done', event.name);
  return { type: 'text', title: '不应该弹出', content: '事件返回值不应弹窗' };
}
async function pluginHandleUIAction(id) {
  if (id === 'raw_json') {
    storage.set('raw_done', 1);
    return JSON.stringify({ bridge_enabled: true });
  }
  if (id === 'empty_text') {
    storage.set('empty_done', 1);
    return { type: 'text', title: '空弹窗', content: '   ' };
  }
  if (id === 'async_text') {
    return { type: 'text', title: '异步成功', content: '操作已完成' };
  }
  return null;
}
"#,
    );

    let mut engine = ErikaEngine::default();
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(&plugin_dir))
        .unwrap();
    settle(&mut engine, |e| {
        row(e, "test.async_init_silent").is_some_and(|p| p.loaded)
            && e.plugins
                .saved
                .storage
                .get("test.async_init_silent")
                .and_then(|s| s.get("init_done"))
                .is_some_and(|v| v == "1")
    });
    // Pump a few extra wakes to ensure the resolved async init promise (`__later` tag=0)
    // has been drained and processed without opening a message modal.
    for _ in 0..5 {
        engine.plugins_wake();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        !engine.state.plugin_panel.has_message,
        "async pluginOnInitialize must not open plugin_message modal, got title={:?} msg={:?}",
        engine.state.plugin_panel.message_title,
        engine.state.plugin_panel.message
    );

    // Async pluginOnEvent returning a text-shaped object must also stay silent.
    engine.plugin_event("play", json!({}));
    settle(&mut engine, |e| {
        e.plugins
            .saved
            .storage
            .get("test.async_init_silent")
            .and_then(|s| s.get("event_done"))
            .is_some_and(|v| v == "\"play\"")
    });
    for _ in 0..5 {
        engine.plugins_wake();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!engine.state.plugin_panel.has_message);

    // Action returning raw JSON string or empty text content must not open an empty modal.
    engine
        .plugin_setting_action_command("test.async_init_silent".into(), "raw_json".into())
        .unwrap();
    settle(&mut engine, |e| {
        e.plugins
            .saved
            .storage
            .get("test.async_init_silent")
            .and_then(|s| s.get("raw_done"))
            .is_some_and(|v| v == "1")
    });
    for _ in 0..5 {
        engine.plugins_wake();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!engine.state.plugin_panel.has_message);

    engine
        .plugin_setting_action_command("test.async_init_silent".into(), "empty_text".into())
        .unwrap();
    settle(&mut engine, |e| {
        e.plugins
            .saved
            .storage
            .get("test.async_init_silent")
            .and_then(|s| s.get("empty_done"))
            .is_some_and(|v| v == "1")
    });
    for _ in 0..5 {
        engine.plugins_wake();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!engine.state.plugin_panel.has_message);

    // Async action returning a valid `{ type: 'text', title, content }` must still open the modal.
    engine
        .plugin_setting_action_command("test.async_init_silent".into(), "async_text".into())
        .unwrap();
    settle(&mut engine, |e| e.state.plugin_panel.has_message);
    assert_eq!(engine.state.plugin_panel.message_title, "异步成功");
    assert_eq!(engine.state.plugin_panel.message, "操作已完成");
    assert!(
        engine
            .plugins
            .later
            .values()
            .all(|p| !matches!(p, Purpose::Action(_)))
    );

    engine
        .uninstall_plugin_command("test.async_init_silent".into())
        .unwrap();
    let _ = std::fs::remove_dir_all(&plugin_dir);
}

fn write_epk_file(root: &std::path::Path, file_name: &str, pack: Value, script: &str) -> PathBuf {
    use std::io::Write;
    let path = root.join(file_name);
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let opt = zip::write::SimpleFileOptions::default();
        zip.start_file("pack.json", opt).unwrap();
        zip.write_all(pack.to_string().as_bytes()).unwrap();
        zip.start_file("main.js", opt).unwrap();
        zip.write_all(script.as_bytes()).unwrap();
        zip.finish().unwrap();
    }
    std::fs::write(&path, cursor.into_inner()).unwrap();
    path
}

#[test]
fn plugin_depends_blocks_install_enforces_enable_cascades_and_orders_startup() {
    let folder = folder();
    let base_pack_json = json!({
        "id": "test.dep_base",
        "name": "前置基础",
        "version": "1.0.0",
        "category": "appearance",
        "permissions": ["player.overlay"],
        "priority": 50,
        "main": "main.js",
    });
    let base_script = r#"
function pluginOnInitialize() { extend.progressStrip('white'); }
"#;
    let child_pack_json = json!({
        "id": "test.dep_child",
        "name": "依赖子插件",
        "version": "1.0.0",
        "category": "appearance",
        "permissions": ["player.layout"],
        "pluginDepends": ["test.dep_base"],
        "priority": 10,
        "main": "main.js",
    });
    let child_script = r#"
function pluginOnInitialize() { extend.playerLayout('mpv'); }
"#;
    let grand_pack_json = json!({
        "id": "test.dep_grand",
        "name": "三级依赖",
        "version": "1.0.0",
        "category": "appearance",
        "permissions": ["player.window_drag"],
        "pluginDepends": ["test.dep_child"],
        "priority": 5,
        "main": "main.js",
    });
    let grand_script = r#"
function pluginOnInitialize() { extend.windowDrag(true); }
"#;

    let base_dir = write_erika_plugin(&folder, "src-dep-base", base_pack_json.clone(), base_script);
    let child_dir = write_erika_plugin(
        &folder,
        "src-dep-child",
        child_pack_json.clone(),
        child_script,
    );
    let grand_dir = write_erika_plugin(
        &folder,
        "src-dep-grand",
        grand_pack_json.clone(),
        grand_script,
    );
    let child_epk = write_epk_file(
        &folder,
        "test.dep_child.epk",
        child_pack_json.clone(),
        child_script,
    );

    let mut engine = ErikaEngine::default();
    engine.state.video = true;
    engine.plugins_wake();
    let base_pack = Pack::from_pack(&base_pack_json).unwrap();
    let child_pack = Pack::from_pack(&child_pack_json).unwrap();
    engine.plugins.listings = vec![
        store::Listing {
            pack: base_pack,
            files: store::Files::Folder(base_dir.display().to_string()),
            package: None,
            package_sha256: None,
            image: None,
            media: Vec::new(),
            plugin_depends: Vec::new(),
        },
        store::Listing {
            pack: child_pack,
            files: store::Files::Folder(child_dir.display().to_string()),
            package: None,
            package_sha256: None,
            image: None,
            media: Vec::new(),
            plugin_depends: vec!["test.dep_base".into()],
        },
    ];
    engine.show_plugins();

    // UI row exposes prerequisite metadata and missing status.
    let market_child = row(&engine, "test.dep_child").unwrap();
    assert_eq!(market_child.depends.len(), 1);
    assert_eq!(market_child.depends[0].id, "test.dep_base");
    assert_eq!(market_child.depends[0].name, "前置基础");
    assert!(!market_child.depends[0].installed);
    assert!(!market_child.depends[0].enabled);
    assert_eq!(market_child.missing_depends, "前置基础");

    // 1. Market install, folder import, and `.epk` import are all blocked when prerequisite is missing.
    let err = engine
        .install_plugin_command("test.dep_child".into())
        .unwrap_err();
    assert_eq!(err.code, "missing_plugin_depends");
    assert!(err.message.contains("前置基础"), "{}", err.message);
    assert!(err.message.contains("test.dep_base"), "{}", err.message);

    let err_folder = engine
        .import_plugin_command(MediaSource::file(&child_dir))
        .unwrap_err();
    assert_eq!(err_folder.code, "missing_plugin_depends");
    assert!(!folder.join("test.dep_child").exists());

    let err_epk = engine
        .import_plugin_command(MediaSource::file(&child_epk))
        .unwrap_err();
    assert_eq!(err_epk.code, "missing_plugin_depends");
    assert!(!folder.join("test.dep_child").exists());

    // 2. Install base, child, and grandchild in order -> all load and project extensions.
    engine
        .import_plugin_command(MediaSource::file(&base_dir))
        .unwrap();
    settle(&mut engine, |e| {
        e.plugins.find("test.dep_base").is_some_and(|p| p.loaded)
    });
    assert_eq!(engine.state.player.progress_strip_color, PluginColor::White);

    engine
        .import_plugin_command(MediaSource::file(&child_dir))
        .unwrap();
    settle(&mut engine, |e| {
        e.plugins.find("test.dep_child").is_some_and(|p| p.loaded)
    });
    engine
        .import_plugin_command(MediaSource::file(&grand_dir))
        .unwrap();
    settle(&mut engine, |e| {
        e.plugins.find("test.dep_grand").is_some_and(|p| p.loaded)
    });

    assert_eq!(engine.state.player.hud_layout, PlayerHudLayout::Mpv);
    assert!(engine.state.player.window_drag_anywhere);
    let installed_child = row(&engine, "test.dep_child").unwrap();
    assert!(installed_child.missing_depends.is_empty());
    assert!(installed_child.disabled_depends.is_empty());
    assert!(installed_child.depends[0].installed && installed_child.depends[0].enabled);

    // 3. Startup topological ordering puts prerequisites before dependents even when dependents have smaller priority.
    let ordered = engine.plugins.topo_sort_ids(&[
        "test.dep_grand".into(),
        "test.dep_child".into(),
        "test.dep_base".into(),
    ]);
    assert_eq!(
        ordered,
        vec!["test.dep_base", "test.dep_child", "test.dep_grand"]
    );

    // 4. Disabling base cascades to child and grandchild, clearing their extensions.
    engine
        .set_plugin_enabled_command("test.dep_base".into(), false)
        .unwrap();
    assert!(!engine.plugins.enabled("test.dep_base"));
    assert!(!engine.plugins.enabled("test.dep_child"));
    assert!(!engine.plugins.enabled("test.dep_grand"));
    assert_eq!(engine.state.player.hud_layout, PlayerHudLayout::Default);
    assert!(!engine.state.player.window_drag_anywhere);
    assert!(matches!(
        &engine.state.notice,
        Some(Notice::PluginDependentsDisabled { names }) if names.contains("依赖子插件") && names.contains("三级依赖")
    ));

    // 5. Enabling child while base is disabled is rejected with clear Chinese message.
    let disabled_child_row = row(&engine, "test.dep_child").unwrap();
    assert_eq!(disabled_child_row.disabled_depends, "前置基础");
    let err_enable = engine
        .set_plugin_enabled_command("test.dep_child".into(), true)
        .unwrap_err();
    assert_eq!(err_enable.code, "disabled_plugin_depends");
    assert!(err_enable.message.contains("需要先启用前置插件"));
    assert!(!engine.plugins.enabled("test.dep_child"));

    // 6. Re-enable base -> child -> grandchild works again.
    engine
        .set_plugin_enabled_command("test.dep_base".into(), true)
        .unwrap();
    engine
        .set_plugin_enabled_command("test.dep_child".into(), true)
        .unwrap();
    engine
        .set_plugin_enabled_command("test.dep_grand".into(), true)
        .unwrap();
    settle(&mut engine, |e| {
        e.state.player.hud_layout == PlayerHudLayout::Mpv && e.state.player.window_drag_anywhere
    });

    // 7. Uninstalling base cascade-disables child and grandchild and clears extensions; re-enabling fails.
    engine
        .uninstall_plugin_command("test.dep_base".into())
        .unwrap();
    assert!(!engine.plugins.enabled("test.dep_child"));
    assert!(!engine.plugins.enabled("test.dep_grand"));
    assert_eq!(engine.state.player.hud_layout, PlayerHudLayout::Default);
    assert!(!engine.state.player.window_drag_anywhere);
    let orphaned_child = row(&engine, "test.dep_child").unwrap();
    assert_eq!(orphaned_child.missing_depends, "前置基础");
    let err_re_enable = engine
        .set_plugin_enabled_command("test.dep_child".into(), true)
        .unwrap_err();
    assert_eq!(err_re_enable.code, "missing_plugin_depends");

    engine
        .uninstall_plugin_command("test.dep_grand".into())
        .unwrap();
    engine
        .uninstall_plugin_command("test.dep_child".into())
        .unwrap();
    let _ = std::fs::remove_dir_all(&base_dir);
    let _ = std::fs::remove_dir_all(&child_dir);
    let _ = std::fs::remove_dir_all(&grand_dir);
    let _ = std::fs::remove_file(&child_epk);
}

#[test]
fn player_layout_and_window_drag_permissions_projection_and_recycle() {
    let folder = folder();

    // Unprivileged plugin calls extend.playerLayout / extend.windowDrag -> must be ignored.
    let unpriv_dir = write_erika_plugin(
        &folder,
        "src-unpriv-layout",
        json!({
            "id": "test.unpriv_layout",
            "name": "无权限布局",
            "version": "1.0.0",
            "category": "appearance",
            "permissions": ["player.overlay"],
            "main": "main.js",
        }),
        r#"
function pluginOnInitialize() {
  extend.playerLayout('mpv');
  extend.windowDrag(true);
  __host.call('extendPlayerLayout', ['mpv']);
  __host.call('extendWindowDrag', [true]);
}
"#,
    );

    // Fake `erika.progress_strip` prerequisite.
    let strip_dir = write_erika_plugin(
        &folder,
        "src-erika-progress-strip",
        json!({
            "id": "erika.progress_strip",
            "name": "底部进度条",
            "version": "1.0.0",
            "category": "appearance",
            "permissions": ["player.overlay"],
            "main": "main.js",
        }),
        r#"
var pluginUIEntries = [
  { id: 'color', title: '进度条颜色', colorSetting: { default: 'white' }, placement: 'playerMenu' },
];
function apply() { extend.progressStrip(settings.getText('color', 'white')); }
function pluginOnInitialize() { apply(); }
function pluginHandleUIAction() { apply(); return null; }
"#,
    );

    // MPV layout + window drag plugin depending on `erika.progress_strip`.
    let mpv_dir = write_erika_plugin(
        &folder,
        "src-mpv-hud",
        json!({
            "id": "test.mpv_hud",
            "name": "MPV 布局",
            "version": "1.0.0",
            "category": "appearance",
            "permissions": ["player.layout", "player.window_drag"],
            "pluginDepends": ["erika.progress_strip"],
            "priority": 20,
            "main": "main.js",
        }),
        r#"
var pluginUIEntries = [
  { id: 'drag', title: '拖动窗口', enabled: true, placement: 'playerMenu' },
  { id: 'mpv', title: '启用 MPV', enabled: true, placement: 'playerMenu' },
];
function apply() {
  extend.playerLayout(settings.getSwitch('mpv', true) ? { style: 'mpv' } : null);
  extend.windowDrag(settings.getSwitch('drag', true) ? true : null);
}
function pluginOnInitialize() { apply(); }
function pluginHandleUIAction() { apply(); return null; }
"#,
    );

    let mut engine = ErikaEngine::default();
    engine.state.video = true;
    engine.plugins_wake();

    // 1. Unprivileged plugin cannot set hud_layout or window_drag_anywhere even via raw `__host.call`.
    engine
        .import_plugin_command(MediaSource::file(&unpriv_dir))
        .unwrap();
    settle(&mut engine, |e| {
        e.plugins
            .find("test.unpriv_layout")
            .is_some_and(|p| p.loaded)
    });
    assert_eq!(engine.state.player.hud_layout, PlayerHudLayout::Default);
    assert!(!engine.state.player.window_drag_anywhere);

    // 2. Install `erika.progress_strip` (with White color) and `test.mpv_hud`.
    engine
        .import_plugin_command(MediaSource::file(&strip_dir))
        .unwrap();
    settle(&mut engine, |e| {
        e.plugins
            .find("erika.progress_strip")
            .is_some_and(|p| p.loaded)
    });
    assert_eq!(engine.state.player.progress_strip_color, PluginColor::White);
    engine
        .set_plugin_menu_color_command(
            "erika.progress_strip".into(),
            "color".into(),
            PluginColor::White,
        )
        .unwrap();
    assert_eq!(engine.state.player.progress_strip_color, PluginColor::White);

    engine
        .import_plugin_command(MediaSource::file(&mpv_dir))
        .unwrap();
    settle(&mut engine, |e| {
        e.plugins.find("test.mpv_hud").is_some_and(|p| p.loaded)
    });
    assert_eq!(engine.state.player.hud_layout, PlayerHudLayout::Mpv);
    assert!(engine.state.player.window_drag_anywhere);

    // 3. Toggling `windowDrag(null)` and `playerLayout(null)` via plugin menu updates PlayerState.
    engine
        .set_plugin_menu_switch_command("test.mpv_hud".into(), "drag".into(), false)
        .unwrap();
    settle(&mut engine, |e| !e.state.player.window_drag_anywhere);
    assert_eq!(engine.state.player.hud_layout, PlayerHudLayout::Mpv);

    engine
        .set_plugin_menu_switch_command("test.mpv_hud".into(), "drag".into(), true)
        .unwrap();
    settle(&mut engine, |e| e.state.player.window_drag_anywhere);

    // 4. Hard guard fallback: if `erika.progress_strip` is not enabled in saved state,
    // `active_hud_layout` falls back to `Default` even while `test.mpv_hud`'s extension entry exists.
    engine
        .plugins
        .saved
        .enabled
        .retain(|id| id != "erika.progress_strip");
    engine.apply_extensions();
    assert_eq!(engine.state.player.hud_layout, PlayerHudLayout::Default);
    assert!(!engine.state.player.window_drag_anywhere);
    engine
        .plugins
        .saved
        .enabled
        .push("erika.progress_strip".into());
    engine.apply_extensions();
    assert_eq!(engine.state.player.hud_layout, PlayerHudLayout::Mpv);
    assert!(engine.state.player.window_drag_anywhere);

    // 5. Multiple layout plugins arbitrate by priority (smaller priority wins);
    // releasing or disabling the higher-priority layout falls back cleanly.
    let hi_layout_dir = write_erika_plugin(
        &folder,
        "src-hi-layout",
        json!({
            "id": "test.hi_layout",
            "name": "高优布局",
            "version": "1.0.0",
            "category": "appearance",
            "permissions": ["player.layout"],
            "priority": 5,
            "main": "main.js",
        }),
        r#"
function pluginOnInitialize() { extend.playerLayout('mpv'); }
"#,
    );
    engine
        .set_plugin_menu_switch_command("test.mpv_hud".into(), "mpv".into(), false)
        .unwrap();
    settle(&mut engine, |e| {
        e.state.player.hud_layout == PlayerHudLayout::Default
    });
    engine
        .import_plugin_command(MediaSource::file(&hi_layout_dir))
        .unwrap();
    settle(&mut engine, |e| {
        e.state.player.hud_layout == PlayerHudLayout::Mpv
    });
    // Disabling the higher-priority plugin falls back to Default since `test.mpv_hud` is off.
    engine
        .set_plugin_enabled_command("test.hi_layout".into(), false)
        .unwrap();
    assert_eq!(engine.state.player.hud_layout, PlayerHudLayout::Default);
    engine
        .uninstall_plugin_command("test.hi_layout".into())
        .unwrap();
    let _ = std::fs::remove_dir_all(&hi_layout_dir);

    // Re-enable `test.mpv_hud`'s layout switch before testing playback recycle.
    engine
        .set_plugin_menu_switch_command("test.mpv_hud".into(), "mpv".into(), true)
        .unwrap();
    settle(&mut engine, |e| {
        e.state.player.hud_layout == PlayerHudLayout::Mpv
    });

    // 6. Playback recycle clears runtime + layout/window_drag projection, and `ensure_playback_plugins` restores it.
    engine.recycle_playback_plugins();
    assert!(!engine.plugins.runtimes.contains_key("test.mpv_hud"));
    assert_eq!(engine.state.player.hud_layout, PlayerHudLayout::Default);
    assert!(!engine.state.player.window_drag_anywhere);

    engine.ensure_playback_plugins();
    settle(&mut engine, |e| {
        e.state.player.hud_layout == PlayerHudLayout::Mpv && e.state.player.window_drag_anywhere
    });

    engine
        .uninstall_plugin_command("test.mpv_hud".into())
        .unwrap();
    engine
        .uninstall_plugin_command("erika.progress_strip".into())
        .unwrap();
    engine
        .uninstall_plugin_command("test.unpriv_layout".into())
        .unwrap();
    assert_eq!(engine.state.player.hud_layout, PlayerHudLayout::Default);
    assert!(!engine.state.player.window_drag_anywhere);
    let _ = std::fs::remove_dir_all(&unpriv_dir);
    let _ = std::fs::remove_dir_all(&strip_dir);
    let _ = std::fs::remove_dir_all(&mpv_dir);
}

#[test]
fn mpv_install_and_toggle_restores_hidden_progress_strip_depend() {
    let folder = folder();
    let strip_dir = write_erika_plugin(
        &folder,
        "src-erika-progress-strip-restore",
        json!({
            "id": "erika.progress_strip",
            "name": "底部进度条",
            "version": "1.0.3",
            "category": "appearance",
            "permissions": ["player.overlay"],
            "main": "main.js",
        }),
        r#"
var SHOW = { id: 'show', title: '底部进度条', enabled: true, placement: 'playerMenu' };
var pluginUIEntries = [SHOW];
function apply() {
  var shown = settings.getSwitch('show', true);
  SHOW.enabled = shown;
  extend.progressStrip(shown ? 'white' : null);
}
function pluginOnInitialize() { apply(); }
function pluginHandleUIAction() { apply(); return null; }
"#,
    );
    let mpv_dir = write_erika_plugin(
        &folder,
        "src-erika-mpv-layout",
        json!({
            "id": "erika.mpv_layout",
            "name": "mpv 风格布局",
            "version": "1.0.0",
            "category": "appearance",
            "pluginDepends": ["erika.progress_strip"],
            "permissions": ["player.layout"],
            "main": "main.js",
        }),
        r#"
var SHOW = { id: 'show', title: 'mpv 风格布局', enabled: true, placement: 'playerMenu' };
var pluginUIEntries = [SHOW];
function apply() {
  var enabled = settings.getSwitch('show', true);
  SHOW.enabled = enabled;
  extend.playerLayout(enabled ? 'mpv' : null);
}
function pluginOnInitialize() { apply(); }
function pluginHandleUIAction() { apply(); return null; }
"#,
    );

    let mut engine = ErikaEngine::default();
    engine.state.video = true;
    engine.plugins_wake();

    engine
        .import_plugin_command(MediaSource::file(&strip_dir))
        .unwrap();
    settle(&mut engine, |e| e.state.player.progress_strip_shown);

    // User previously turned off the progress strip switch while keeping the plugin enabled.
    engine
        .set_plugin_menu_switch_command("erika.progress_strip".into(), "show".into(), false)
        .unwrap();
    settle(&mut engine, |e| !e.state.player.progress_strip_shown);

    // Installing `erika.mpv_layout` automatically restores its prerequisite's `show` switch.
    engine
        .import_plugin_command(MediaSource::file(&mpv_dir))
        .unwrap();
    settle(&mut engine, |e| {
        e.state.player.hud_layout == PlayerHudLayout::Mpv && e.state.player.progress_strip_shown
    });

    // Turning `erika.mpv_layout` off, hiding `erika.progress_strip`, then turning `mpv` back on also restores it.
    engine
        .set_plugin_menu_switch_command("erika.mpv_layout".into(), "show".into(), false)
        .unwrap();
    settle(&mut engine, |e| {
        e.state.player.hud_layout == PlayerHudLayout::Default
    });
    engine
        .set_plugin_menu_switch_command("erika.progress_strip".into(), "show".into(), false)
        .unwrap();
    settle(&mut engine, |e| !e.state.player.progress_strip_shown);
    engine
        .set_plugin_menu_switch_command("erika.mpv_layout".into(), "show".into(), true)
        .unwrap();
    settle(&mut engine, |e| {
        e.state.player.hud_layout == PlayerHudLayout::Mpv && e.state.player.progress_strip_shown
    });

    engine
        .uninstall_plugin_command("erika.mpv_layout".into())
        .unwrap();
    engine
        .uninstall_plugin_command("erika.progress_strip".into())
        .unwrap();
    let _ = std::fs::remove_dir_all(&strip_dir);
    let _ = std::fs::remove_dir_all(&mpv_dir);
}
