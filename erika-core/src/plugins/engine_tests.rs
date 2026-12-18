//! A NipaPlay plugin, run in Boa through the engine as the app runs it.

use super::*;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const ECHO: &str = r#"
const pluginManifest = {
  id: 'test.echo',
  name: '回声',
  version: '1.0.0',
  minHostVersion: '9.9.9',
  description: '测试用插件',
  author: 'Erika',
  permissions: ['ui.dialog', 'danmaku.modify', 'storage'],
};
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
fn a_nipaplay_plugin_runs_as_it_did_there() {
    let folder = folder();
    let script = folder.join("echo.js");
    std::fs::write(&script, ECHO).unwrap();
    let mut engine = ErikaEngine::default();
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(&script))
        .unwrap();
    settle(&mut engine, |engine| {
        row(engine, "test.echo").is_some_and(|p| p.loaded)
    });

    // Imported, turned on and loaded, its version requirement dropped.
    let plugin = row(&engine, "test.echo").unwrap();
    assert!(plugin.installed && plugin.enabled && plugin.nipaplay && plugin.has_settings);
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

/// Every plugin of NipaPlay's real market installs and loads. It reads the
/// network: `cargo test -p erika-core real_market -- --ignored --nocapture`.
#[test]
#[ignore]
fn the_real_market_installs_and_loads() {
    folder();
    let (listings, errors) = store::read_index(store::NIPAPLAY_INDEX)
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
const pluginManifest = {
  id: 'test.resolver', name: '解析', version: '1.0.0', minHostVersion: '1.0.0',
  permissions: ['url.resolve'],
};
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
    let script = folder.join("resolver.js");
    std::fs::write(&script, RESOLVER).unwrap();
    let mut engine = ErikaEngine::default();
    let kernel = Arc::new(crate::player::tests::FakeKernel::default());
    engine.kernel = Some(kernel.clone());
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(&script))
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
}

/// A kernel that keeps the comments it is given, by track.
#[derive(Default)]
struct Shown(Mutex<BTreeMap<String, Vec<String>>>);

impl crate::kernel::Kernel for Shown {
    fn ready(&self) -> bool {
        true
    }
    fn open(&self, _url: &str, _start: f64) {}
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
        let comments: Value = serde_json::from_str(contents).map_err(|e| e.to_string())?;
        let texts: Vec<String> = comments
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["content"].as_str().unwrap().to_string())
            .collect();
        let count = texts.len();
        self.0.lock().unwrap().insert(name.to_string(), texts);
        Ok(count)
    }
    fn send_danmaku(&self, _text: &str, _rgb: u32) {}
    fn capture(&self, _path: &std::path::Path, _width: Option<u32>) {}
    fn close(&self) {}
    fn playback(&self) -> crate::kernel::Playback {
        Default::default()
    }
}

const TRIM: &str = r#"
const pluginManifest = {
  id: 'test.trim', name: '去掉哈哈', version: '1.0.0', minHostVersion: '1.0.0',
  permissions: ['danmaku.modify'], priority: 10,
};
function pluginOnEvent(event) {
  if (event.name !== 'danmakuLoaded') return;
  var kept = event.data.danmaku.filter(function (c) { return c.content !== '哈哈哈'; });
  danmaku.replace({ count: kept.length, comments: kept });
}
"#;

const HIDE: &str = r#"
const pluginManifest = {
  id: 'test.hide', name: '屏蔽剧透', version: '1.0.0', minHostVersion: '1.0.0',
  permissions: ['danmaku.modify'], priority: 20,
};
var pluginBlockWords = ['剧透'];
"#;

#[test]
fn comments_pass_along_the_plugins_and_their_block_lists() {
    let folder = folder();
    for (name, script) in [("trim.js", TRIM), ("hide.js", HIDE)] {
        std::fs::write(folder.join(name), script).unwrap();
    }
    let mut engine = ErikaEngine::default();
    let shown = Arc::new(Shown::default());
    engine.kernel = Some(shown.clone());
    engine.state.video = true;
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(folder.join("trim.js")))
        .unwrap();
    engine
        .import_plugin_command(MediaSource::file(folder.join("hide.js")))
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
        shown.0.lock().unwrap()["弹弹play"] == ["好看"]
    });

    // Turned off, what it took out comes back.
    engine
        .set_plugin_enabled_command("test.trim".into(), false)
        .unwrap();
    assert_eq!(shown.0.lock().unwrap()["弹弹play"], ["好看", "哈哈哈"]);
    for id in ["test.trim", "test.hide"] {
        engine.uninstall_plugin_command(id.into()).unwrap();
    }
    assert_eq!(shown.0.lock().unwrap()["弹弹play"].len(), 3);
}

const OVERLAY: &str = r#"
const pluginManifest = {
  id: 'test.overlay', name: '画面叠加', version: '1.0.0', minHostVersion: '1.0.0',
  permissions: ['player.overlay'],
};
var pluginUIEntries = [
  { id: 'show', title: '显示', enabled: true, placement: 'danmakuMenu' },
  { id: 'color', title: '颜色', colorSetting: { default: 'red' }, placement: 'danmakuMenu' },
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
    std::fs::write(folder.join("overlay.js"), OVERLAY).unwrap();
    let mut engine = ErikaEngine::default();
    let shown = Arc::new(Shown::default());
    engine.kernel = Some(shown.clone());
    engine.state.video = true;
    engine.state.duration = 10.0;
    engine.state.progress = 0.5;
    engine.plugins_wake();
    engine
        .import_plugin_command(MediaSource::file(folder.join("overlay.js")))
        .unwrap();
    settle(&mut engine, |engine| {
        !engine.state.player.progress_strip.is_empty()
    });

    // Its legacy placement routes two settings to playback settings; the third stays on its page.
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
}

#[test]
fn separate_overlay_plugins_keep_their_progress_density_and_settings() {
    let folder = folder();
    for (id, extend, color, placement) in [
        ("test.strip", "progressStrip", "green", "playerMenu"),
        ("test.density", "danmakuDensity", "red", "danmakuMenu"),
    ] {
        let script = format!(
            r#"
const pluginManifest = {{
  id: '{id}', name: '{id}', version: '1.0.0', minHostVersion: '1.0.0',
  permissions: ['player.overlay'],
}};
var pluginUIEntries = [
  {{ id: 'show', title: '显示', enabled: true, placement: '{placement}' }},
];
function apply() {{ extend.{extend}(settings.getSwitch('show', true) ? '{color}' : null); }}
function pluginOnInitialize() {{ apply(); }}
function pluginHandleUIAction(id) {{ apply(); return null; }}
"#
        );
        std::fs::write(folder.join(format!("{id}.js")), script).unwrap();
    }
    let mut engine = ErikaEngine::default();
    let shown = Arc::new(Shown::default());
    engine.kernel = Some(shown.clone());
    engine.state.video = true;
    engine.state.duration = 10.0;
    engine.state.progress = 0.5;
    engine.plugins_wake();
    for id in ["test.strip", "test.density"] {
        engine
            .import_plugin_command(MediaSource::file(folder.join(format!("{id}.js"))))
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
