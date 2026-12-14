#[doc(hidden)]
mod console;
pub use console::*;
use std::str::FromStr;
use std::sync::{Arc, RwLock, RwLockReadGuard};
use tracing::level_filters::LevelFilter;
use tracing_subscriber::{filter::Targets, Layer, Registry};
use wasm_bindgen::prelude::*;

#[deprecated(since = "1.0.0", note = "Rename WASMLayerConfig to WasmLayerConfig.")]
pub type WASMLayerConfig = WasmLayerConfig;

fn parse_targets_lossy(directives: &str) -> Targets {
    let mut targets = Targets::new();
    let mut any_valid = false;
    for raw_part in directives.split(',') {
        let part = raw_part.trim();
        if part.is_empty() {
            continue;
        }
        // Parse each non-empty segment through `Targets::from_str` individually so:
        // - trailing/empty commas cannot turn into `LevelFilter::from_str("")` (`ERROR`),
        // - invalid directives (e.g. `foo=verbose`) are ignored without dropping valid ones,
        // - bare target names (e.g. `hyper_video_web`) still enable that target at `TRACE`.
        if let Ok(parsed) = Targets::from_str(part) {
            any_valid = true;
            if let Some(default_level) = parsed.default_level() {
                targets = targets.with_default(default_level);
            }
            for (target, level) in parsed.iter() {
                targets = targets.with_target(target.to_owned(), level);
            }
        }
    }
    if !any_valid {
        return Targets::new().with_default(LevelFilter::ERROR);
    }
    targets
}

/// Dynamic target/level log filter backed by [`Targets`].
#[derive(Debug, Clone)]
pub struct LogFilter(Arc<RwLock<Targets>>);

impl Default for LogFilter {
    fn default() -> Self {
        Targets::new().with_default(LevelFilter::ERROR).into()
    }
}

impl From<Targets> for LogFilter {
    fn from(filter: Targets) -> Self {
        Self(Arc::new(RwLock::new(filter)))
    }
}

impl LogFilter {
    /// Parse `directives` (e.g. `"info,hyper_video_app_core=debug"`), ignoring malformed entries.
    pub fn new(directives: impl AsRef<str>) -> Self {
        parse_targets_lossy(directives.as_ref()).into()
    }

    pub(crate) fn read(&self) -> RwLockReadGuard<'_, Targets> {
        self.0.read().unwrap()
    }

    /// Replace the active directives with `directives`.
    pub fn update(&self, directives: impl AsRef<str>) {
        *self.0.write().unwrap() = parse_targets_lossy(directives.as_ref());
    }

    /// The highest level enabled for any target.
    pub fn max_level_hint(&self) -> Option<LevelFilter> {
        Layer::<Registry>::max_level_hint(&*self.read())
    }
}

/// JavaScript logger callback function.
/// Takes: level (string), module_path (string), message (string)
#[wasm_bindgen]
extern "C" {
    pub type JsLogger;

    #[wasm_bindgen(structural, method, js_name = log)]
    pub fn log(this: &JsLogger, level: &str, module_path: &str, message: &str);
}

/// Wrapper for JsLogger that implements Send + Sync.
/// SAFETY: WASM is single-threaded, so Send and Sync are safe.
pub struct SafeJsLogger(JsLogger);

impl SafeJsLogger {
    pub fn new(logger: JsLogger) -> Self {
        Self(logger)
    }

    pub fn log(&self, level: &str, module_path: &str, message: &str) {
        self.0.log(level, module_path, message)
    }
}

// SAFETY: WASM runs in a single-threaded environment
unsafe impl Send for SafeJsLogger {}
unsafe impl Sync for SafeJsLogger {}

///Configuration parameters for the [WasmLayer](crate::prelude::WasmLayer).
pub struct WasmLayerConfig {
    /// In dev-tools, report timings of traces
    pub report_logs_in_timings: bool,
    /// See [ConsoleConfig]
    pub console: ConsoleConfig,
    /// Static maximum log level, [`Self::filter`] is dynamically evaluated.
    pub max_level: Option<tracing::Level>,
    /// Dynamic log filter, see [`LogFilter`];
    pub filter: LogFilter,
    /// Show/hide fields of types
    pub show_fields: bool,
    /// Show origin (line number, source)
    pub show_origin: bool,
    /// Optional URL to prepend to origins. E.g. to allow for showing full file paths that can be navigated when logged in the browser console.
    pub origin_base_url: Option<String>,
    /// Optional JavaScript logger to use instead of console
    pub js_logger: Option<Arc<SafeJsLogger>>,
}

impl Default for WasmLayerConfig {
    fn default() -> Self {
        WasmLayerConfig {
            report_logs_in_timings: true,
            console: ConsoleConfig::ReportWithConsoleColor,
            max_level: None,
            filter: LogFilter::new("trace"),
            show_fields: true,
            show_origin: true,
            origin_base_url: None,
            js_logger: None,
        }
    }
}

impl WasmLayerConfig {
    /// Create a default [WasmLayerConfig]
    pub fn new() -> WasmLayerConfig {
        WasmLayerConfig::default()
    }

    /// Set whether events should appear in performance Timings
    pub fn set_report_logs_in_timings(&mut self, report_logs_in_timings: bool) -> &mut Self {
        self.report_logs_in_timings = report_logs_in_timings;
        self
    }

    /// Set the maximal level on which events should be displayed
    pub fn set_max_level(&mut self, max_level: tracing::Level) -> &mut Self {
        self.max_level = Some(max_level);
        self
    }

    /// See [`LogFilter`]
    pub fn set_env_filter(&mut self, env_filter: impl Into<LogFilter>) -> &mut Self {
        self.filter = env_filter.into();
        self
    }

    /// Set if and how events should be displayed in the browser console
    pub fn set_console_config(&mut self, console_config: ConsoleConfig) -> &mut Self {
        self.console = console_config;
        self
    }

    pub fn set_show_origin(&mut self, show_origin: bool) -> &mut Self {
        self.show_origin = show_origin;
        self
    }

    /// Set if events will show additional fields, usually the file or line.
    pub fn set_show_fields(&mut self, show_fields: bool) -> &mut Self {
        self.show_fields = show_fields;
        self
    }

    /// Set the base URL for origins. This can be used to show full file paths in the browser console.
    pub fn set_origin_base_url(&mut self, origin_base_url: impl ToString) -> &mut Self {
        self.origin_base_url = Some(origin_base_url.to_string());
        self
    }

    /// Set a JavaScript logger to use instead of console logging
    pub fn set_js_logger(&mut self, logger: JsLogger) -> &mut Self {
        self.js_logger = Some(Arc::new(SafeJsLogger::new(logger)));
        self
    }

    /// True if the console reporting spans
    pub fn console_enabled(&self) -> bool {
        self.console.reporting_enabled()
    }
}

#[test]
fn test_default_built_config() {
    let config = WasmLayerConfig::new();

    assert!(config.report_logs_in_timings);
    assert_eq!(config.console, ConsoleConfig::ReportWithConsoleColor);
    assert_eq!(config.max_level, None);
    assert!(config.show_fields);
    assert!(config.show_origin);
    assert_eq!(config.origin_base_url, None);
    assert!(config.js_logger.is_none());
}

#[test]
fn test_set_report_logs_in_timings() {
    let mut config = WasmLayerConfig::new();
    config.set_report_logs_in_timings(false);

    assert!(!config.report_logs_in_timings);
}

#[test]
fn test_set_console_config_no_reporting() {
    let mut config = WasmLayerConfig::new();
    config.set_console_config(ConsoleConfig::NoReporting);

    assert!(!config.console.reporting_enabled());
}

#[test]
fn test_set_console_config_without_color() {
    let mut config = WasmLayerConfig::new();
    config.set_console_config(ConsoleConfig::ReportWithoutConsoleColor);

    assert_eq!(config.console, ConsoleConfig::ReportWithoutConsoleColor);
}

#[test]
fn test_set_console_config_with_color() {
    let mut config = WasmLayerConfig::new();
    config.set_console_config(ConsoleConfig::ReportWithConsoleColor);

    assert_eq!(config.console, ConsoleConfig::ReportWithConsoleColor);
}

#[test]
fn test_set_config_log_level_warn() {
    let mut config = WasmLayerConfig::new();
    config.set_max_level(tracing::Level::WARN);

    assert_eq!(config.max_level, Some(tracing::Level::WARN));
}

#[test]
fn test_update_log_filter() {
    let config = WasmLayerConfig::new();
    let filter = config.filter;
    assert_eq!(
        filter.max_level_hint(),
        Some(tracing::level_filters::LevelFilter::TRACE)
    );

    filter.update("info");

    assert_eq!(
        filter.max_level_hint(),
        Some(tracing::level_filters::LevelFilter::INFO)
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing::Level;

    #[test]
    fn parses_standard_and_targeted_directives() {
        let filter = LogFilter::new("warn,hyper_video_app_core::streaming=trace");
        assert!(filter.read().would_enable("other_crate", &Level::WARN));
        assert!(!filter.read().would_enable("other_crate", &Level::INFO));
        assert!(filter
            .read()
            .would_enable("hyper_video_app_core::streaming::send", &Level::TRACE));
    }

    #[test]
    fn trailing_comma_preserves_default_level() {
        let filter = LogFilter::new("info,");
        assert!(filter.read().would_enable("other_crate", &Level::INFO));
        assert!(!filter.read().would_enable("other_crate", &Level::DEBUG));
    }

    #[test]
    fn empty_or_comma_only_defaults_to_error() {
        for input in ["", ",", " , "] {
            let filter = LogFilter::new(input);
            assert!(
                filter.read().would_enable("any", &Level::ERROR),
                "input={input:?}"
            );
            assert!(
                !filter.read().would_enable("any", &Level::WARN),
                "input={input:?}"
            );
        }
    }

    #[test]
    fn lossy_parsing_skips_invalid_segments_and_keeps_bare_targets() {
        let filter = LogFilter::new("info,foo=verbose,hyper_video_web=debug,hyper_video_app_core");
        assert!(filter.read().would_enable("other_crate", &Level::INFO));
        assert!(!filter.read().would_enable("other_crate", &Level::DEBUG));
        assert!(filter
            .read()
            .would_enable("hyper_video_web::worker", &Level::DEBUG));
        assert!(filter
            .read()
            .would_enable("hyper_video_app_core::session", &Level::TRACE));
    }

    #[test]
    fn dynamic_update_replaces_filter() {
        let filter = LogFilter::new("trace");
        assert!(filter.read().would_enable("any", &Level::TRACE));
        filter.update("info");
        assert!(!filter.read().would_enable("any", &Level::DEBUG));
        assert!(filter.read().would_enable("any", &Level::INFO));
    }
}
