//! A native app whose WebUI is open has two kernels: liberika, for what this
//! device plays, and the browser's, for what a page plays. There is one
//! playback, as there is one engine: a video started from a page plays in that
//! page, and one started anywhere else plays here. Whichever plays takes every
//! other call, so a window can control what a page plays and the other way
//! round.

use super::{
    DanmakuConfig, FilterTarget, Kernel, KernelUpscalerCapabilities, OperationResult, Playback,
    PlaybackEngineConfig, SubtitleStylePayload, UpscalerTarget,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub struct Router {
    native: Arc<dyn Kernel>,
    web: Arc<dyn Kernel>,
    /// What plays now is the page's.
    browser: AtomicBool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::tests::FakeKernel;

    #[test]
    fn captured_entry_routes_headers_to_the_selected_backend() {
        let native = Arc::new(FakeKernel::default());
        let web = Arc::new(FakeKernel::default());
        let router = Router::install(native.clone(), web.clone());
        let url = "https://example.invalid/movie";
        router
            .prepare_source_from(url, Some(bern::Entry::Web))
            .unwrap();
        router
            .open_with_headers(url, 30., vec![("X-Test".into(), "web".into())])
            .unwrap();
        assert!(native.opens.lock().unwrap().is_empty());
        assert_eq!(
            web.opens.lock().unwrap()[0].2,
            [("X-Test".into(), "web".into())]
        );
        router
            .prepare_source_from(url, Some(bern::Entry::Ui))
            .unwrap();
        router
            .open_with_headers(url, 40., vec![("X-Test".into(), "native".into())])
            .unwrap();
        assert_eq!(
            native.opens.lock().unwrap()[0].2,
            [("X-Test".into(), "native".into())]
        );
        assert_eq!(web.opens.lock().unwrap().len(), 1);
    }
}

fn from_page() -> bool {
    bern::current_entry() == Some(bern::Entry::Web)
}

impl Router {
    pub fn install(native: Arc<dyn Kernel>, web: Arc<dyn Kernel>) -> Arc<dyn Kernel> {
        Arc::new(Router {
            native,
            web,
            browser: AtomicBool::new(false),
        })
    }

    fn active(&self) -> &Arc<dyn Kernel> {
        if self.browser.load(Ordering::Relaxed) {
            &self.web
        } else {
            &self.native
        }
    }
}

impl Kernel for Router {
    fn is_browser(&self) -> bool {
        from_page() || self.browser.load(Ordering::Relaxed)
    }
    fn file_name(&self, url: &str) -> Option<String> {
        self.web
            .file_name(url)
            .or_else(|| self.native.file_name(url))
    }
    /// A new source: where it plays is decided here.
    fn prepare_source(&self, url: &str) -> Result<(), String> {
        self.prepare_source_from(url, bern::current_entry())
    }
    fn prepare_source_from(&self, url: &str, entry: Option<bern::Entry>) -> Result<(), String> {
        let browser = entry == Some(bern::Entry::Web);
        if browser != self.browser.swap(browser, Ordering::Relaxed) {
            // What played on the other side stops.
            let other = if browser { &self.native } else { &self.web };
            other.close();
        }
        self.active().prepare_source(url)
    }
    fn browser_file(&self, client: &str, url: &str, name: &str) -> Result<(), String> {
        self.web.browser_file(client, url, name)
    }
    fn browser_exchange(&self, client: &str, packet: &str) -> Result<String, String> {
        self.web.browser_exchange(client, packet)
    }
    fn ready(&self) -> bool {
        // Before a source is chosen, liberika's frontend answers.
        self.native.ready() || self.web.ready()
    }
    fn open(&self, url: &str, start: f64) {
        self.active().open(url, start);
    }
    fn open_with_headers(
        &self,
        url: &str,
        start: f64,
        headers: Vec<(String, String)>,
    ) -> Result<(), String> {
        self.active().open_with_headers(url, start, headers)
    }
    fn play(&self) {
        self.active().play();
    }
    fn pause(&self) {
        self.active().pause();
    }
    fn seek(&self, seconds: f64) {
        self.active().seek(seconds);
    }
    fn set_volume(&self, volume: f64) {
        self.active().set_volume(volume);
    }
    fn set_muted(&self, muted: bool) {
        self.active().set_muted(muted);
    }
    fn set_rate(&self, rate: f64) {
        self.active().set_rate(rate);
    }
    fn set_debug_hud(&self, enabled: bool) {
        self.active().set_debug_hud(enabled);
    }
    fn set_hardware_decode(&self, enabled: bool) {
        self.active().set_hardware_decode(enabled);
    }
    fn set_engine_config(&self, config: &PlaybackEngineConfig) {
        self.active().set_engine_config(config);
    }
    fn gpu_adapters(&self) -> Vec<(String, String)> {
        self.active().gpu_adapters()
    }
    fn select_audio(&self, id: i64) {
        self.active().select_audio(id);
    }
    fn select_subtitle(&self, id: Option<i64>) {
        self.active().select_subtitle(id);
    }
    fn add_subtitle(&self, url: &str) {
        self.active().add_subtitle(url);
    }
    fn remove_subtitle(&self, id: i64) -> Result<(), String> {
        self.active().remove_subtitle(id)
    }
    fn set_subtitle_scale(&self, scale: f64) {
        self.active().set_subtitle_scale(scale);
    }
    fn set_subtitle_supersampling(&self, enabled: bool) {
        self.active().set_subtitle_supersampling(enabled);
    }
    fn set_subtitle_delay(&self, seconds: f64) {
        self.active().set_subtitle_delay(seconds);
    }
    fn set_subtitle_style(&self, style: &SubtitleStylePayload) {
        self.active().set_subtitle_style(style);
    }
    fn register_subtitle_font_file(&self, path: &Path) -> Result<(), String> {
        self.active().register_subtitle_font_file(path)
    }
    fn clear_subtitle_fonts(&self) {
        self.active().clear_subtitle_fonts();
    }
    fn upscaler_capabilities(&self) -> KernelUpscalerCapabilities {
        self.active().upscaler_capabilities()
    }
    fn set_enhancement(&self, target: UpscalerTarget) {
        self.active().set_enhancement(target);
    }
    fn set_filter(&self, target: FilterTarget) {
        self.active().set_filter(target);
    }
    fn set_danmaku(&self, config: &DanmakuConfig) {
        self.active().set_danmaku(config);
    }
    fn add_danmaku(&self, name: &str, contents: &str) -> Result<usize, String> {
        self.active().add_danmaku(name, contents)
    }
    fn set_danmaku_track_enabled(&self, id: i64, enabled: bool) {
        self.active().set_danmaku_track_enabled(id, enabled);
    }
    fn set_danmaku_track_offset(&self, id: i64, seconds: f64) {
        self.active().set_danmaku_track_offset(id, seconds);
    }
    fn remove_danmaku_track(&self, id: i64) {
        self.active().remove_danmaku_track(id);
    }
    fn send_danmaku(&self, text: &str, rgb: u32) {
        self.active().send_danmaku(text, rgb);
    }
    fn mount_danmaku_file(&self, url: &str, name: &str) -> bool {
        self.active().mount_danmaku_file(url, name)
    }
    fn take_danmaku_result(&self) -> Option<(String, Result<usize, String>)> {
        self.active().take_danmaku_result()
    }
    fn captured_source(&self) -> Option<String> {
        self.active().captured_source()
    }
    fn capture(&self, path: &Path, width: Option<u32>) {
        self.active().capture(path, width);
    }
    fn capture_with_danmaku(&self, path: &Path, width: Option<u32>, with_danmaku: bool) {
        self.active()
            .capture_with_danmaku(path, width, with_danmaku);
    }
    fn capture_now(&self, path: &Path, width: Option<u32>, timeout: Duration) -> bool {
        self.active().capture_now(path, width, timeout)
    }
    fn export_gif(
        &self,
        output_path: PathBuf,
        start: f64,
        end: f64,
        high_quality: bool,
    ) -> Result<(), String> {
        self.active()
            .export_gif(output_path, start, end, high_quality)
    }
    fn export_diagnostics(&self, output_path: PathBuf) -> Result<String, String> {
        self.active().export_diagnostics(output_path)
    }
    fn close(&self) {
        self.active().close();
    }
    fn playback(&self) -> Playback {
        self.active().playback()
    }
    fn take_results(&self) -> Vec<OperationResult> {
        self.active().take_results()
    }
}
