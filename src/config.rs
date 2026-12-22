use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const DEFAULT_URL: &str = "http://adsb.local/data/aircraft.json";
pub const APP_DIR_NAME: &str = "ads-b-tui";
pub const DEFAULT_CONFIG_FILE: &str = "adsb-tui.toml";
pub const DEFAULT_REFRESH_SECS: u64 = 2;
pub const DEFAULT_STALE_SECS: u64 = 60;
pub const DEFAULT_HIDE_STALE: bool = false;
pub const DEFAULT_LOW_NIC: i64 = 5;
pub const DEFAULT_LOW_NAC: i64 = 8;
pub const DEFAULT_TRAIL_LEN: u64 = 6;
pub const DEFAULT_FAVORITES_FILE: &str = "adsb-favorites.txt";
pub const DEFAULT_WATCHLIST_FILE: &str = "adsb-watchlist.toml";
pub const DEFAULT_WATCHLIST_ENABLED: bool = true;
pub const DEFAULT_ALLOW_HTTP: bool = true;
pub const DEFAULT_API_KEY_HEADER: &str = "api-auth";
pub const DEFAULT_ROUTE_BASE: &str = "https://api.airplanes.live";
pub const DEFAULT_ROUTE_TTL_SECS: u64 = 3600;
pub const DEFAULT_ROUTE_REFRESH_SECS: u64 = 15;
pub const DEFAULT_ROUTE_BATCH: u64 = 20;
pub const DEFAULT_ROUTE_TIMEOUT_SECS: u64 = 6;
pub const DEFAULT_ROUTE_MODE: &str = "routeset";
pub const DEFAULT_ROUTE_PATH: &str = "tar1090/data/routes.json";
pub const DEFAULT_UI_FPS: u64 = 10;
pub const DEFAULT_SMOOTH_MODE: bool = true;
pub const DEFAULT_SMOOTH_MERGE: bool = true;
pub const DEFAULT_RATE_WINDOW_MS: u64 = 300;
pub const DEFAULT_RATE_MIN_SECS: f64 = 0.25;
pub const DEFAULT_NOTIFY_RADIUS_MI: f64 = 10.0;
pub const DEFAULT_OVERPASS_MI: f64 = 0.5;
pub const DEFAULT_NOTIFY_COOLDOWN_SECS: u64 = 120;
pub const DEFAULT_ALTITUDE_TREND_ARROWS: bool = true;
pub const DEFAULT_COLUMN_CACHE: bool = true;
pub const DEFAULT_TRACK_ARROWS: bool = true;
pub const DEFAULT_STATS_METRIC_1: &str = "msg_rate_total";
pub const DEFAULT_STATS_METRIC_2: &str = "kbps_total";
pub const DEFAULT_STATS_METRIC_3: &str = "msg_rate_avg";
pub const DEFAULT_FLAGS_ENABLED: bool = true;
pub const DEFAULT_FLAG_STYLE: &str = "emoji";
pub const DEFAULT_DEMO_MODE: bool = false;
pub const DEFAULT_RADAR_RANGE_NM: f64 = 200.0;
/// `0.0` means "auto": the aspect is derived from the terminal size so a circle
/// looks round on standard 2:1 terminal cells. Positive values set a manual Y/X scale.
pub const DEFAULT_RADAR_ASPECT: f64 = 0.0;
/// Smallest accepted manual aspect ratio.
pub const MIN_RADAR_ASPECT: f64 = 0.2;
pub const DEFAULT_RADAR_RENDERER: &str = "canvas";
pub const DEFAULT_RADAR_LABELS: bool = false;
pub const DEFAULT_RADAR_BLIP: &str = "dot";
pub const DEFAULT_ROLE_ENABLED: bool = true;
pub const DEFAULT_ROLE_HIGHLIGHT: bool = true;

#[derive(Debug, Clone, Default)]
struct PathEnv {
    xdg_config_home: Option<PathBuf>,
    xdg_data_home: Option<PathBuf>,
    home: Option<PathBuf>,
}

#[derive(Debug)]
struct ResolvedConfigPath {
    path: PathBuf,
    required: bool,
}

impl PathEnv {
    fn from_env() -> Self {
        Self {
            xdg_config_home: env_path("XDG_CONFIG_HOME"),
            xdg_data_home: env_path("XDG_DATA_HOME"),
            home: env_path("HOME"),
        }
    }
}

fn env_path(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn default_config_dir_from_env(paths: &PathEnv) -> PathBuf {
    paths
        .xdg_config_home
        .clone()
        .or_else(|| paths.home.as_ref().map(|home| home.join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join(APP_DIR_NAME)
}

fn default_data_dir_from_env(paths: &PathEnv) -> PathBuf {
    paths
        .xdg_data_home
        .clone()
        .or_else(|| paths.home.as_ref().map(|home| home.join(".local/share")))
        .unwrap_or_else(|| PathBuf::from(".local/share"))
        .join(APP_DIR_NAME)
}

fn default_config_path_from_env(paths: &PathEnv) -> PathBuf {
    default_config_dir_from_env(paths).join(DEFAULT_CONFIG_FILE)
}

fn resolve_config_path(
    explicit_config: Option<PathBuf>,
    env_config: Option<PathBuf>,
    paths: &PathEnv,
    current_dir: &Path,
) -> ResolvedConfigPath {
    if let Some(path) = explicit_config {
        return ResolvedConfigPath {
            path,
            required: true,
        };
    }

    if let Some(path) = env_config {
        return ResolvedConfigPath {
            path,
            required: false,
        };
    }

    let local_config = current_dir.join(DEFAULT_CONFIG_FILE);
    if local_config.exists() {
        return ResolvedConfigPath {
            path: local_config,
            required: false,
        };
    }

    ResolvedConfigPath {
        path: default_config_path_from_env(paths),
        required: false,
    }
}

fn resolve_data_file_path(path: &str, paths: &PathEnv) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let file_path = PathBuf::from(trimmed);
    if file_path.is_absolute() {
        file_path
    } else {
        default_data_dir_from_env(paths).join(file_path)
    }
    .to_string_lossy()
    .into_owned()
}

fn resolve_data_file_paths(config: &mut Config, paths: &PathEnv) {
    config.favorites_file = resolve_data_file_path(&config.favorites_file, paths);
    config.watchlist_file = resolve_data_file_path(&config.watchlist_file, paths);
    config.log_file = resolve_data_file_path(&config.log_file, paths);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigKind {
    Str,
    Bool,
    Int,
    Float,
}

#[derive(Clone, Copy, Debug)]
pub enum ConfigValue {
    Str(&'static str),
    Bool(bool),
    Int(i64),
    Float(f64),
}

impl ConfigValue {
    pub fn to_string_value(self) -> String {
        match self {
            ConfigValue::Str(value) => value.to_string(),
            ConfigValue::Bool(value) => value.to_string(),
            ConfigValue::Int(value) => value.to_string(),
            ConfigValue::Float(value) => format!("{value}"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ConfigSpec {
    pub key: &'static str,
    pub kind: ConfigKind,
    pub default: Option<ConfigValue>,
}

impl ConfigSpec {
    pub fn default_string(self) -> String {
        self.default
            .map(|value| value.to_string_value())
            .unwrap_or_default()
    }
}

/// Normalizes the configured radar aspect: `0` (or any non-positive value) selects
/// the automatic aspect derived from the terminal size, positive values are manual
/// Y/X scale factors clamped to [`MIN_RADAR_ASPECT`].
pub fn sanitize_radar_aspect(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value.max(MIN_RADAR_ASPECT)
    } else {
        0.0
    }
}

pub fn config_specs() -> &'static [ConfigSpec] {
    static SPECS: &[ConfigSpec] = &[
        ConfigSpec {
            key: "url",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str(DEFAULT_URL)),
        },
        ConfigSpec {
            key: "url_template",
            kind: ConfigKind::Str,
            default: None,
        },
        ConfigSpec {
            key: "refresh_secs",
            kind: ConfigKind::Int,
            default: Some(ConfigValue::Int(DEFAULT_REFRESH_SECS as i64)),
        },
        ConfigSpec {
            key: "insecure",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(false)),
        },
        ConfigSpec {
            key: "allow_http",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(DEFAULT_ALLOW_HTTP)),
        },
        ConfigSpec {
            key: "allow_insecure",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(false)),
        },
        ConfigSpec {
            key: "stale_secs",
            kind: ConfigKind::Int,
            default: Some(ConfigValue::Int(DEFAULT_STALE_SECS as i64)),
        },
        ConfigSpec {
            key: "low_nic",
            kind: ConfigKind::Int,
            default: Some(ConfigValue::Int(DEFAULT_LOW_NIC)),
        },
        ConfigSpec {
            key: "low_nac",
            kind: ConfigKind::Int,
            default: Some(ConfigValue::Int(DEFAULT_LOW_NAC)),
        },
        ConfigSpec {
            key: "trail_len",
            kind: ConfigKind::Int,
            default: Some(ConfigValue::Int(DEFAULT_TRAIL_LEN as i64)),
        },
        ConfigSpec {
            key: "hide_stale",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(DEFAULT_HIDE_STALE)),
        },
        ConfigSpec {
            key: "favorites_file",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str(DEFAULT_FAVORITES_FILE)),
        },
        ConfigSpec {
            key: "api_key",
            kind: ConfigKind::Str,
            default: None,
        },
        ConfigSpec {
            key: "api_key_header",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str(DEFAULT_API_KEY_HEADER)),
        },
        ConfigSpec {
            key: "log_enabled",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(false)),
        },
        ConfigSpec {
            key: "log_level",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str("info")),
        },
        ConfigSpec {
            key: "log_file",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str("adsb-tui.log")),
        },
        ConfigSpec {
            key: "watchlist_enabled",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(DEFAULT_WATCHLIST_ENABLED)),
        },
        ConfigSpec {
            key: "watchlist_file",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str(DEFAULT_WATCHLIST_FILE)),
        },
        ConfigSpec {
            key: "filter",
            kind: ConfigKind::Str,
            default: None,
        },
        ConfigSpec {
            key: "layout",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str("full")),
        },
        ConfigSpec {
            key: "theme",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str("default")),
        },
        ConfigSpec {
            key: "radar_range_nm",
            kind: ConfigKind::Float,
            default: Some(ConfigValue::Float(DEFAULT_RADAR_RANGE_NM)),
        },
        ConfigSpec {
            key: "radar_aspect",
            kind: ConfigKind::Float,
            default: Some(ConfigValue::Float(DEFAULT_RADAR_ASPECT)),
        },
        ConfigSpec {
            key: "radar_renderer",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str(DEFAULT_RADAR_RENDERER)),
        },
        ConfigSpec {
            key: "radar_labels",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(DEFAULT_RADAR_LABELS)),
        },
        ConfigSpec {
            key: "radar_blip",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str(DEFAULT_RADAR_BLIP)),
        },
        ConfigSpec {
            key: "site_lat",
            kind: ConfigKind::Float,
            default: None,
        },
        ConfigSpec {
            key: "site_lon",
            kind: ConfigKind::Float,
            default: None,
        },
        ConfigSpec {
            key: "site_alt_m",
            kind: ConfigKind::Float,
            default: None,
        },
        ConfigSpec {
            key: "demo_mode",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(DEFAULT_DEMO_MODE)),
        },
        ConfigSpec {
            key: "route_enabled",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(true)),
        },
        ConfigSpec {
            key: "route_base",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str(DEFAULT_ROUTE_BASE)),
        },
        ConfigSpec {
            key: "route_mode",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str(DEFAULT_ROUTE_MODE)),
        },
        ConfigSpec {
            key: "route_path",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str(DEFAULT_ROUTE_PATH)),
        },
        ConfigSpec {
            key: "route_ttl_secs",
            kind: ConfigKind::Int,
            default: Some(ConfigValue::Int(DEFAULT_ROUTE_TTL_SECS as i64)),
        },
        ConfigSpec {
            key: "route_refresh_secs",
            kind: ConfigKind::Int,
            default: Some(ConfigValue::Int(DEFAULT_ROUTE_REFRESH_SECS as i64)),
        },
        ConfigSpec {
            key: "route_batch",
            kind: ConfigKind::Int,
            default: Some(ConfigValue::Int(DEFAULT_ROUTE_BATCH as i64)),
        },
        ConfigSpec {
            key: "route_timeout_secs",
            kind: ConfigKind::Int,
            default: Some(ConfigValue::Int(DEFAULT_ROUTE_TIMEOUT_SECS as i64)),
        },
        ConfigSpec {
            key: "ui_fps",
            kind: ConfigKind::Int,
            default: Some(ConfigValue::Int(DEFAULT_UI_FPS as i64)),
        },
        ConfigSpec {
            key: "smooth_mode",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(DEFAULT_SMOOTH_MODE)),
        },
        ConfigSpec {
            key: "smooth_merge",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(DEFAULT_SMOOTH_MERGE)),
        },
        ConfigSpec {
            key: "rate_window_ms",
            kind: ConfigKind::Int,
            default: Some(ConfigValue::Int(DEFAULT_RATE_WINDOW_MS as i64)),
        },
        ConfigSpec {
            key: "rate_min_secs",
            kind: ConfigKind::Float,
            default: Some(ConfigValue::Float(DEFAULT_RATE_MIN_SECS)),
        },
        ConfigSpec {
            key: "notify_radius_mi",
            kind: ConfigKind::Float,
            default: Some(ConfigValue::Float(DEFAULT_NOTIFY_RADIUS_MI)),
        },
        ConfigSpec {
            key: "overpass_mi",
            kind: ConfigKind::Float,
            default: Some(ConfigValue::Float(DEFAULT_OVERPASS_MI)),
        },
        ConfigSpec {
            key: "notify_cooldown_secs",
            kind: ConfigKind::Int,
            default: Some(ConfigValue::Int(DEFAULT_NOTIFY_COOLDOWN_SECS as i64)),
        },
        ConfigSpec {
            key: "altitude_trend_arrows",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(DEFAULT_ALTITUDE_TREND_ARROWS)),
        },
        ConfigSpec {
            key: "track_arrows",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(DEFAULT_TRACK_ARROWS)),
        },
        ConfigSpec {
            key: "stats_metric_1",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str(DEFAULT_STATS_METRIC_1)),
        },
        ConfigSpec {
            key: "stats_metric_2",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str(DEFAULT_STATS_METRIC_2)),
        },
        ConfigSpec {
            key: "stats_metric_3",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str(DEFAULT_STATS_METRIC_3)),
        },
        ConfigSpec {
            key: "column_cache",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(DEFAULT_COLUMN_CACHE)),
        },
        ConfigSpec {
            key: "flags_enabled",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(DEFAULT_FLAGS_ENABLED)),
        },
        ConfigSpec {
            key: "flag_style",
            kind: ConfigKind::Str,
            default: Some(ConfigValue::Str(DEFAULT_FLAG_STYLE)),
        },
        ConfigSpec {
            key: "role_enabled",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(DEFAULT_ROLE_ENABLED)),
        },
        ConfigSpec {
            key: "role_highlight",
            kind: ConfigKind::Bool,
            default: Some(ConfigValue::Bool(DEFAULT_ROLE_HIGHLIGHT)),
        },
    ];
    SPECS
}

#[derive(Debug, Clone)]
pub struct Config {
    pub url: String,
    pub urls: Vec<String>,
    pub url_template: Option<String>,
    pub url_templates: Vec<String>,
    pub refresh: Duration,
    pub insecure: bool,
    pub allow_http: bool,
    pub allow_insecure: bool,
    pub config_path: PathBuf,
    pub stale_secs: u64,
    pub hide_stale: bool,
    pub low_nic: i64,
    pub low_nac: i64,
    pub trail_len: u64,
    pub favorites: Vec<String>,
    pub favorites_file: String,
    pub watchlist_enabled: bool,
    pub watchlist_file: String,
    pub api_key: String,
    pub api_key_header: String,
    pub log_enabled: bool,
    pub log_level: String,
    pub log_file: String,
    pub filter: String,
    pub layout: String,
    pub theme: String,
    pub radar_range_nm: f64,
    pub radar_aspect: f64,
    pub radar_renderer: String,
    pub radar_labels: bool,
    pub radar_blip: String,
    pub site_lat: Option<f64>,
    pub site_lon: Option<f64>,
    pub site_alt_m: Option<f64>,
    pub route_enabled: bool,
    pub route_base: String,
    pub route_ttl_secs: u64,
    pub route_refresh_secs: u64,
    pub route_batch: u64,
    pub route_timeout_secs: u64,
    pub route_mode: String,
    pub route_path: String,
    pub ui_fps: u64,
    pub smooth_mode: bool,
    pub smooth_merge: bool,
    pub rate_window_ms: u64,
    pub rate_min_secs: f64,
    pub notify_radius_mi: f64,
    pub overpass_mi: f64,
    pub notify_cooldown_secs: u64,
    pub altitude_trend_arrows: bool,
    pub column_cache: bool,
    pub track_arrows: bool,
    pub flags_enabled: bool,
    pub flag_style: String,
    pub demo_mode: bool,
    pub stats_metric_1: String,
    pub stats_metric_2: String,
    pub stats_metric_3: String,
    pub role_enabled: bool,
    pub role_highlight: bool,
}

#[derive(Debug, Default, Deserialize)]
struct FileConfig {
    url: Option<String>,
    urls: Option<Vec<String>>,
    url_template: Option<String>,
    url_templates: Option<Vec<String>>,
    refresh_secs: Option<u64>,
    insecure: Option<bool>,
    allow_http: Option<bool>,
    allow_insecure: Option<bool>,
    stale_secs: Option<u64>,
    hide_stale: Option<bool>,
    low_nic: Option<i64>,
    low_nac: Option<i64>,
    trail_len: Option<u64>,
    favorites: Option<Vec<String>>,
    favorites_file: Option<String>,
    watchlist_enabled: Option<bool>,
    watchlist_file: Option<String>,
    api_key: Option<String>,
    api_key_header: Option<String>,
    log_enabled: Option<bool>,
    log_level: Option<String>,
    log_file: Option<String>,
    filter: Option<String>,
    layout: Option<String>,
    theme: Option<String>,
    radar_range_nm: Option<f64>,
    radar_aspect: Option<f64>,
    radar_renderer: Option<String>,
    radar_labels: Option<bool>,
    radar_blip: Option<String>,
    site_lat: Option<f64>,
    site_lon: Option<f64>,
    site_alt_m: Option<f64>,
    route_enabled: Option<bool>,
    route_base: Option<String>,
    route_ttl_secs: Option<u64>,
    route_refresh_secs: Option<u64>,
    route_batch: Option<u64>,
    route_timeout_secs: Option<u64>,
    route_mode: Option<String>,
    route_path: Option<String>,
    ui_fps: Option<u64>,
    smooth_mode: Option<bool>,
    smooth_merge: Option<bool>,
    rate_window_ms: Option<u64>,
    rate_min_secs: Option<f64>,
    notify_radius_mi: Option<f64>,
    overpass_mi: Option<f64>,
    notify_cooldown_secs: Option<u64>,
    altitude_trend_arrows: Option<bool>,
    column_cache: Option<bool>,
    track_arrows: Option<bool>,
    flags_enabled: Option<bool>,
    flag_style: Option<String>,
    demo_mode: Option<bool>,
    stats_metric_1: Option<String>,
    stats_metric_2: Option<String>,
    stats_metric_3: Option<String>,
    role_enabled: Option<bool>,
    role_highlight: Option<bool>,
}

pub fn parse_args() -> Result<Config> {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut explicit_config: Option<PathBuf> = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--config" {
            let value = iter
                .next()
                .ok_or_else(|| anyhow!("--config needs a value"))?;
            explicit_config = Some(PathBuf::from(value));
        }
    }

    let env_paths = PathEnv::from_env();
    let env_config = env::var("ADSB_CONFIG").ok().map(PathBuf::from);
    let current_dir = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let resolved_config = resolve_config_path(
        explicit_config.clone(),
        env_config,
        &env_paths,
        &current_dir,
    );
    let config_path = resolved_config.path;

    let mut config = Config {
        url: DEFAULT_URL.to_string(),
        urls: vec![DEFAULT_URL.to_string()],
        url_template: None,
        url_templates: Vec::new(),
        refresh: Duration::from_secs(DEFAULT_REFRESH_SECS),
        insecure: false,
        allow_http: DEFAULT_ALLOW_HTTP,
        allow_insecure: false,
        config_path: config_path.clone(),
        stale_secs: DEFAULT_STALE_SECS,
        hide_stale: DEFAULT_HIDE_STALE,
        low_nic: DEFAULT_LOW_NIC,
        low_nac: DEFAULT_LOW_NAC,
        trail_len: DEFAULT_TRAIL_LEN,
        favorites: Vec::new(),
        favorites_file: DEFAULT_FAVORITES_FILE.to_string(),
        watchlist_enabled: DEFAULT_WATCHLIST_ENABLED,
        watchlist_file: DEFAULT_WATCHLIST_FILE.to_string(),
        api_key: String::new(),
        api_key_header: DEFAULT_API_KEY_HEADER.to_string(),
        log_enabled: false,
        log_level: "info".to_string(),
        log_file: "adsb-tui.log".to_string(),
        filter: String::new(),
        layout: "full".to_string(),
        theme: "default".to_string(),
        radar_range_nm: DEFAULT_RADAR_RANGE_NM,
        radar_aspect: DEFAULT_RADAR_ASPECT,
        radar_renderer: DEFAULT_RADAR_RENDERER.to_string(),
        radar_labels: DEFAULT_RADAR_LABELS,
        radar_blip: DEFAULT_RADAR_BLIP.to_string(),
        site_lat: None,
        site_lon: None,
        site_alt_m: None,
        route_enabled: true,
        route_base: DEFAULT_ROUTE_BASE.to_string(),
        route_ttl_secs: DEFAULT_ROUTE_TTL_SECS,
        route_refresh_secs: DEFAULT_ROUTE_REFRESH_SECS,
        route_batch: DEFAULT_ROUTE_BATCH,
        route_timeout_secs: DEFAULT_ROUTE_TIMEOUT_SECS,
        route_mode: DEFAULT_ROUTE_MODE.to_string(),
        route_path: DEFAULT_ROUTE_PATH.to_string(),
        ui_fps: DEFAULT_UI_FPS,
        smooth_mode: DEFAULT_SMOOTH_MODE,
        smooth_merge: DEFAULT_SMOOTH_MERGE,
        rate_window_ms: DEFAULT_RATE_WINDOW_MS,
        rate_min_secs: DEFAULT_RATE_MIN_SECS,
        notify_radius_mi: DEFAULT_NOTIFY_RADIUS_MI,
        overpass_mi: DEFAULT_OVERPASS_MI,
        notify_cooldown_secs: DEFAULT_NOTIFY_COOLDOWN_SECS,
        altitude_trend_arrows: DEFAULT_ALTITUDE_TREND_ARROWS,
        column_cache: DEFAULT_COLUMN_CACHE,
        track_arrows: DEFAULT_TRACK_ARROWS,
        flags_enabled: DEFAULT_FLAGS_ENABLED,
        flag_style: DEFAULT_FLAG_STYLE.to_string(),
        demo_mode: DEFAULT_DEMO_MODE,
        stats_metric_1: DEFAULT_STATS_METRIC_1.to_string(),
        stats_metric_2: DEFAULT_STATS_METRIC_2.to_string(),
        stats_metric_3: DEFAULT_STATS_METRIC_3.to_string(),
        role_enabled: DEFAULT_ROLE_ENABLED,
        role_highlight: DEFAULT_ROLE_HIGHLIGHT,
    };

    if config_path.exists() {
        if let Some(file_config) = load_file_config(&config_path)? {
            apply_file_config(&mut config, file_config);
        }
    } else if resolved_config.required {
        return Err(anyhow!("Config file not found: {}", config_path.display()));
    }

    config.config_path = config_path.clone();

    if let Ok(url) = env::var("ADSB_URL") {
        config.url = url;
    }
    if let Ok(value) = env::var("ADSB_URLS") {
        let urls = split_list(&value);
        if !urls.is_empty() {
            config.urls = urls;
        }
    }
    if let Ok(value) = env::var("ADSB_URL_TEMPLATE") {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            config.url_template = Some(trimmed.to_string());
        }
    }
    if let Ok(value) = env::var("ADSB_URL_TEMPLATES") {
        let templates = split_list(&value);
        if !templates.is_empty() {
            config.url_templates = templates;
        }
    }
    if let Ok(value) = env::var("ADSB_REFRESH") {
        if let Ok(secs) = value.parse::<u64>() {
            config.refresh = Duration::from_secs(secs);
        }
    }
    if let Ok(value) = env::var("ADSB_INSECURE") {
        config.insecure = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_ALLOW_HTTP") {
        config.allow_http = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_ALLOW_INSECURE") {
        config.allow_insecure = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_STALE_SECS") {
        if let Ok(secs) = value.parse::<u64>() {
            config.stale_secs = secs.max(1);
        }
    }
    if let Ok(value) = env::var("ADSB_HIDE_STALE") {
        config.hide_stale = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_LOW_NIC") {
        if let Ok(val) = value.parse::<i64>() {
            config.low_nic = val;
        }
    }
    if let Ok(value) = env::var("ADSB_LOW_NAC") {
        if let Ok(val) = value.parse::<i64>() {
            config.low_nac = val;
        }
    }
    if let Ok(value) = env::var("ADSB_TRAIL_LEN") {
        if let Ok(val) = value.parse::<u64>() {
            config.trail_len = val.max(1);
        }
    }
    if let Ok(value) = env::var("ADSB_FILTER") {
        config.filter = value;
    }
    if let Ok(value) = env::var("ADSB_FAVORITES") {
        config.favorites = value
            .split(',')
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .collect();
    }
    if let Ok(value) = env::var("ADSB_FAVORITES_FILE") {
        config.favorites_file = value;
    }
    if let Ok(value) = env::var("ADSB_API_KEY") {
        config.api_key = value;
    }
    if let Ok(value) = env::var("ADSB_API_KEY_HEADER") {
        config.api_key_header = value;
    }
    if let Ok(value) = env::var("ADSB_LOG_ENABLED") {
        config.log_enabled = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_LOG_LEVEL") {
        config.log_level = value;
    }

    if config.urls.is_empty() {
        config.urls.push(config.url.clone());
    }
    if config.url.trim().is_empty() {
        if let Some(first) = config.urls.first() {
            config.url = first.clone();
        }
    } else if let Some(first) = config.urls.first() {
        if first != &config.url {
            let mut urls = config.urls.clone();
            urls.retain(|u| !u.trim().is_empty());
            if urls.is_empty() {
                urls.push(config.url.clone());
            } else {
                urls[0] = config.url.clone();
            }
            config.urls = urls;
        }
    }
    if let Ok(value) = env::var("ADSB_LOG_FILE") {
        config.log_file = value;
    }
    if let Ok(value) = env::var("ADSB_WATCHLIST_ENABLED") {
        config.watchlist_enabled = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_WATCHLIST_FILE") {
        config.watchlist_file = value;
    }
    if let Ok(value) = env::var("ADSB_LAYOUT") {
        config.layout = value;
    }
    if let Ok(value) = env::var("ADSB_THEME") {
        config.theme = value;
    }
    if let Ok(value) = env::var("ADSB_FLAG_STYLE") {
        config.flag_style = value;
    }
    if let Ok(value) = env::var("ADSB_DEMO_MODE") {
        config.demo_mode = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_RADAR_RANGE_NM") {
        if let Ok(val) = value.parse::<f64>() {
            config.radar_range_nm = val.max(1.0);
        }
    }
    if let Ok(value) = env::var("ADSB_RADAR_ASPECT") {
        if let Ok(val) = value.parse::<f64>() {
            config.radar_aspect = sanitize_radar_aspect(val);
        }
    }
    if let Ok(value) = env::var("ADSB_RADAR_RENDERER") {
        config.radar_renderer = value;
    }
    if let Ok(value) = env::var("ADSB_RADAR_LABELS") {
        config.radar_labels = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_RADAR_BLIP") {
        config.radar_blip = value;
    }
    if let Ok(value) = env::var("ADSB_SITE_LAT") {
        if let Ok(val) = value.parse::<f64>() {
            config.site_lat = Some(val);
        }
    }
    if let Ok(value) = env::var("ADSB_SITE_LON") {
        if let Ok(val) = value.parse::<f64>() {
            config.site_lon = Some(val);
        }
    }
    if let Ok(value) = env::var("ADSB_SITE_ALT_M") {
        if let Ok(val) = value.parse::<f64>() {
            config.site_alt_m = Some(val);
        }
    }
    if let Ok(value) = env::var("ADSB_ROUTE_ENABLED") {
        config.route_enabled = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_ROUTE_BASE") {
        config.route_base = value;
    }
    if let Ok(value) = env::var("ADSB_ROUTE_TTL") {
        if let Ok(val) = value.parse::<u64>() {
            config.route_ttl_secs = val;
        }
    }
    if let Ok(value) = env::var("ADSB_ROUTE_REFRESH") {
        if let Ok(val) = value.parse::<u64>() {
            config.route_refresh_secs = val;
        }
    }
    if let Ok(value) = env::var("ADSB_ROUTE_BATCH") {
        if let Ok(val) = value.parse::<u64>() {
            config.route_batch = val.max(1);
        }
    }
    if let Ok(value) = env::var("ADSB_ROUTE_TIMEOUT") {
        if let Ok(val) = value.parse::<u64>() {
            config.route_timeout_secs = val.max(2);
        }
    }
    if let Ok(value) = env::var("ADSB_ROUTE_MODE") {
        config.route_mode = value;
    }
    if let Ok(value) = env::var("ADSB_ROUTE_PATH") {
        config.route_path = value;
    }
    if let Ok(value) = env::var("ADSB_UI_FPS") {
        if let Ok(val) = value.parse::<u64>() {
            config.ui_fps = val;
        }
    }
    if let Ok(value) = env::var("ADSB_SMOOTH") {
        config.smooth_mode = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_SMOOTH_MERGE") {
        config.smooth_merge = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_RATE_WINDOW_MS") {
        if let Ok(val) = value.parse::<u64>() {
            config.rate_window_ms = val.max(50);
        }
    }
    if let Ok(value) = env::var("ADSB_RATE_MIN_SECS") {
        if let Ok(val) = value.parse::<f64>() {
            config.rate_min_secs = val.max(0.05);
        }
    }
    if let Ok(value) = env::var("ADSB_NOTIFY_MI") {
        if let Ok(val) = value.parse::<f64>() {
            config.notify_radius_mi = val.max(0.1);
        }
    }
    if let Ok(value) = env::var("ADSB_OVERPASS_MI") {
        if let Ok(val) = value.parse::<f64>() {
            config.overpass_mi = val.max(0.05);
        }
    }
    if let Ok(value) = env::var("ADSB_NOTIFY_COOLDOWN") {
        if let Ok(val) = value.parse::<u64>() {
            config.notify_cooldown_secs = val.max(10);
        }
    }
    if let Ok(value) = env::var("ADSB_ALT_TREND") {
        config.altitude_trend_arrows = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_COLUMN_CACHE") {
        config.column_cache = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_TRACK_ARROWS") {
        config.track_arrows = matches!(value.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Ok(value) = env::var("ADSB_STATS_METRIC_1") {
        config.stats_metric_1 = value;
    }
    if let Ok(value) = env::var("ADSB_STATS_METRIC_2") {
        config.stats_metric_2 = value;
    }
    if let Ok(value) = env::var("ADSB_STATS_METRIC_3") {
        config.stats_metric_3 = value;
    }

    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--config" => {
                iter.next();
            }
            "--url" => {
                config.url = iter
                    .next()
                    .ok_or_else(|| anyhow!("--url needs a value"))?
                    .to_string();
            }
            "--url-template" => {
                config.url_template = Some(
                    iter.next()
                        .ok_or_else(|| anyhow!("--url-template needs a value"))?
                        .to_string(),
                );
            }
            "--refresh" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--refresh needs a value"))?;
                let secs: u64 = value.parse()?;
                config.refresh = Duration::from_secs(secs);
            }
            "--insecure" => {
                config.insecure = true;
            }
            "--allow-http" => {
                config.allow_http = true;
            }
            "--allow-insecure" => {
                config.allow_insecure = true;
            }
            "--stale" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--stale needs a value"))?;
                let secs: u64 = value.parse()?;
                config.stale_secs = secs.max(1);
            }
            "--hide-stale" => {
                config.hide_stale = true;
            }
            "--show-stale" => {
                config.hide_stale = false;
            }
            "--low-nic" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--low-nic needs a value"))?;
                config.low_nic = value.parse()?;
            }
            "--low-nac" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--low-nac needs a value"))?;
                config.low_nac = value.parse()?;
            }
            "--trail" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--trail needs a value"))?;
                let len: u64 = value.parse()?;
                config.trail_len = len.max(1);
            }
            "--filter" => {
                config.filter = iter
                    .next()
                    .ok_or_else(|| anyhow!("--filter needs a value"))?
                    .to_string();
            }
            "--favorite" => {
                if let Some(value) = iter.next() {
                    config.favorites.push(value.to_string());
                } else {
                    return Err(anyhow!("--favorite needs a value"));
                }
            }
            "--favorites-file" => {
                config.favorites_file = iter
                    .next()
                    .ok_or_else(|| anyhow!("--favorites-file needs a value"))?
                    .to_string();
            }
            "--api-key" => {
                config.api_key = iter
                    .next()
                    .ok_or_else(|| anyhow!("--api-key needs a value"))?
                    .to_string();
            }
            "--api-key-header" => {
                config.api_key_header = iter
                    .next()
                    .ok_or_else(|| anyhow!("--api-key-header needs a value"))?
                    .to_string();
            }
            "--log" => {
                config.log_enabled = true;
            }
            "--no-log" => {
                config.log_enabled = false;
            }
            "--log-level" => {
                config.log_level = iter
                    .next()
                    .ok_or_else(|| anyhow!("--log-level needs a value"))?
                    .to_string();
            }
            "--log-file" => {
                config.log_file = iter
                    .next()
                    .ok_or_else(|| anyhow!("--log-file needs a value"))?
                    .to_string();
            }
            "--watchlist-file" => {
                config.watchlist_file = iter
                    .next()
                    .ok_or_else(|| anyhow!("--watchlist-file needs a value"))?
                    .to_string();
            }
            "--watchlist" => {
                config.watchlist_enabled = true;
            }
            "--no-watchlist" => {
                config.watchlist_enabled = false;
            }
            "--layout" => {
                config.layout = iter
                    .next()
                    .ok_or_else(|| anyhow!("--layout needs a value"))?
                    .to_string();
            }
            "--theme" => {
                config.theme = iter
                    .next()
                    .ok_or_else(|| anyhow!("--theme needs a value"))?
                    .to_string();
            }
            "--flag-style" => {
                config.flag_style = iter
                    .next()
                    .ok_or_else(|| anyhow!("--flag-style needs a value"))?
                    .to_string();
            }
            "--demo-mode" => {
                config.demo_mode = true;
            }
            "--no-demo-mode" => {
                config.demo_mode = false;
            }
            "--radar-range-nm" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--radar-range-nm needs a value"))?;
                config.radar_range_nm = value.parse::<f64>()?.max(1.0);
            }
            "--radar-aspect" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--radar-aspect needs a value"))?;
                config.radar_aspect = sanitize_radar_aspect(value.parse::<f64>()?);
            }
            "--radar-renderer" => {
                config.radar_renderer = iter
                    .next()
                    .ok_or_else(|| anyhow!("--radar-renderer needs a value"))?
                    .to_string();
            }
            "--radar-blip" => {
                config.radar_blip = iter
                    .next()
                    .ok_or_else(|| anyhow!("--radar-blip needs a value"))?
                    .to_string();
            }
            "--radar-labels" => {
                config.radar_labels = true;
            }
            "--no-radar-labels" => {
                config.radar_labels = false;
            }
            "--site-lat" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--site-lat needs a value"))?;
                config.site_lat = Some(value.parse()?);
            }
            "--site-lon" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--site-lon needs a value"))?;
                config.site_lon = Some(value.parse()?);
            }
            "--site-alt-m" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--site-alt-m needs a value"))?;
                config.site_alt_m = Some(value.parse()?);
            }
            "--route-base" => {
                config.route_base = iter
                    .next()
                    .ok_or_else(|| anyhow!("--route-base needs a value"))?
                    .to_string();
            }
            "--route-ttl" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--route-ttl needs a value"))?;
                let val: u64 = value.parse()?;
                config.route_ttl_secs = val;
            }
            "--route-refresh" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--route-refresh needs a value"))?;
                let val: u64 = value.parse()?;
                config.route_refresh_secs = val;
            }
            "--route-batch" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--route-batch needs a value"))?;
                let val: u64 = value.parse()?;
                config.route_batch = val.max(1);
            }
            "--route-timeout" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--route-timeout needs a value"))?;
                let val: u64 = value.parse()?;
                config.route_timeout_secs = val.max(2);
            }
            "--route-disable" => {
                config.route_enabled = false;
            }
            "--route-mode" => {
                config.route_mode = iter
                    .next()
                    .ok_or_else(|| anyhow!("--route-mode needs a value"))?
                    .to_string();
            }
            "--route-path" => {
                config.route_path = iter
                    .next()
                    .ok_or_else(|| anyhow!("--route-path needs a value"))?
                    .to_string();
            }
            "--ui-fps" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--ui-fps needs a value"))?;
                config.ui_fps = value.parse()?;
            }
            "--smooth" => {
                config.smooth_mode = true;
            }
            "--no-smooth" => {
                config.smooth_mode = false;
            }
            "--smooth-merge" => {
                config.smooth_merge = true;
            }
            "--no-smooth-merge" => {
                config.smooth_merge = false;
            }
            "--alt-arrows" => {
                config.altitude_trend_arrows = true;
            }
            "--no-alt-arrows" => {
                config.altitude_trend_arrows = false;
            }
            "--rate-window-ms" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--rate-window-ms needs a value"))?;
                config.rate_window_ms = value.parse::<u64>()?.max(50);
            }
            "--rate-min-secs" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--rate-min-secs needs a value"))?;
                config.rate_min_secs = value.parse::<f64>()?.max(0.05);
            }
            "--notify-mi" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--notify-mi needs a value"))?;
                config.notify_radius_mi = value.parse::<f64>()?.max(0.1);
            }
            "--overpass-mi" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--overpass-mi needs a value"))?;
                config.overpass_mi = value.parse::<f64>()?.max(0.05);
            }
            "--notify-cooldown" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--notify-cooldown needs a value"))?;
                config.notify_cooldown_secs = value.parse::<u64>()?.max(10);
            }
            "--column-cache" => {
                config.column_cache = true;
            }
            "--no-column-cache" => {
                config.column_cache = false;
            }
            "--track-arrows" => {
                config.track_arrows = true;
            }
            "--no-track-arrows" => {
                config.track_arrows = false;
            }
            "--stats-metric-1" => {
                config.stats_metric_1 = iter
                    .next()
                    .ok_or_else(|| anyhow!("--stats-metric-1 needs a value"))?
                    .to_string();
            }
            "--stats-metric-2" => {
                config.stats_metric_2 = iter
                    .next()
                    .ok_or_else(|| anyhow!("--stats-metric-2 needs a value"))?
                    .to_string();
            }
            "--stats-metric-3" => {
                config.stats_metric_3 = iter
                    .next()
                    .ok_or_else(|| anyhow!("--stats-metric-3 needs a value"))?
                    .to_string();
            }
            "-h" | "--help" => {
                print_help();
                std::process::exit(0);
            }
            other => {
                return Err(anyhow!("Unknown argument: {other}"));
            }
        }
    }

    resolve_data_file_paths(&mut config, &env_paths);
    normalize_urls(&mut config);
    validate_security(&config)?;
    Ok(config)
}

fn load_file_config(path: &Path) -> Result<Option<FileConfig>> {
    let content = fs::read_to_string(path)
        .with_context(|| format!("Failed to read config: {}", path.display()))?;
    let cfg: FileConfig = toml::from_str(&content)
        .with_context(|| format!("Failed to parse config: {}", path.display()))?;
    Ok(Some(cfg))
}

fn apply_file_config(target: &mut Config, file: FileConfig) {
    if let Some(url) = file.url {
        target.url = url;
    }
    if let Some(urls) = file.urls {
        target.urls = urls;
    }
    if let Some(url_template) = file.url_template {
        target.url_template = Some(url_template);
    }
    if let Some(url_templates) = file.url_templates {
        target.url_templates = url_templates;
    }
    if let Some(refresh) = file.refresh_secs {
        target.refresh = Duration::from_secs(refresh);
    }
    if let Some(insecure) = file.insecure {
        target.insecure = insecure;
    }
    if let Some(allow_http) = file.allow_http {
        target.allow_http = allow_http;
    }
    if let Some(allow_insecure) = file.allow_insecure {
        target.allow_insecure = allow_insecure;
    }
    if let Some(stale_secs) = file.stale_secs {
        target.stale_secs = stale_secs.max(1);
    }
    if let Some(hide_stale) = file.hide_stale {
        target.hide_stale = hide_stale;
    }
    if let Some(low_nic) = file.low_nic {
        target.low_nic = low_nic;
    }
    if let Some(low_nac) = file.low_nac {
        target.low_nac = low_nac;
    }
    if let Some(trail_len) = file.trail_len {
        target.trail_len = trail_len.max(1);
    }
    if let Some(favorites) = file.favorites {
        target.favorites = favorites;
    }
    if let Some(favorites_file) = file.favorites_file {
        target.favorites_file = favorites_file;
    }
    if let Some(api_key) = file.api_key {
        target.api_key = api_key;
    }
    if let Some(api_key_header) = file.api_key_header {
        target.api_key_header = api_key_header;
    }
    if let Some(log_enabled) = file.log_enabled {
        target.log_enabled = log_enabled;
    }
    if let Some(log_level) = file.log_level {
        target.log_level = log_level;
    }
    if let Some(log_file) = file.log_file {
        target.log_file = log_file;
    }
    if let Some(watchlist_enabled) = file.watchlist_enabled {
        target.watchlist_enabled = watchlist_enabled;
    }
    if let Some(watchlist_file) = file.watchlist_file {
        target.watchlist_file = watchlist_file;
    }
    if let Some(filter) = file.filter {
        target.filter = filter;
    }
    if let Some(layout) = file.layout {
        target.layout = layout;
    }
    if let Some(theme) = file.theme {
        target.theme = theme;
    }
    if let Some(radar_range_nm) = file.radar_range_nm {
        target.radar_range_nm = radar_range_nm.max(1.0);
    }
    if let Some(radar_aspect) = file.radar_aspect {
        target.radar_aspect = sanitize_radar_aspect(radar_aspect);
    }
    if let Some(radar_renderer) = file.radar_renderer {
        target.radar_renderer = radar_renderer;
    }
    if let Some(radar_labels) = file.radar_labels {
        target.radar_labels = radar_labels;
    }
    if let Some(radar_blip) = file.radar_blip {
        target.radar_blip = radar_blip;
    }
    if let Some(site_lat) = file.site_lat {
        target.site_lat = Some(site_lat);
    }
    if let Some(site_lon) = file.site_lon {
        target.site_lon = Some(site_lon);
    }
    if let Some(site_alt_m) = file.site_alt_m {
        target.site_alt_m = Some(site_alt_m);
    }
    if let Some(route_enabled) = file.route_enabled {
        target.route_enabled = route_enabled;
    }
    if let Some(route_base) = file.route_base {
        target.route_base = route_base;
    }
    if let Some(route_ttl_secs) = file.route_ttl_secs {
        target.route_ttl_secs = route_ttl_secs;
    }
    if let Some(route_refresh_secs) = file.route_refresh_secs {
        target.route_refresh_secs = route_refresh_secs;
    }
    if let Some(route_batch) = file.route_batch {
        target.route_batch = route_batch.max(1);
    }
    if let Some(route_timeout_secs) = file.route_timeout_secs {
        target.route_timeout_secs = route_timeout_secs.max(2);
    }
    if let Some(route_mode) = file.route_mode {
        target.route_mode = route_mode;
    }
    if let Some(route_path) = file.route_path {
        target.route_path = route_path;
    }
    if let Some(ui_fps) = file.ui_fps {
        target.ui_fps = ui_fps;
    }
    if let Some(smooth_mode) = file.smooth_mode {
        target.smooth_mode = smooth_mode;
    }
    if let Some(smooth_merge) = file.smooth_merge {
        target.smooth_merge = smooth_merge;
    }
    if let Some(rate_window_ms) = file.rate_window_ms {
        target.rate_window_ms = rate_window_ms.max(50);
    }
    if let Some(rate_min_secs) = file.rate_min_secs {
        target.rate_min_secs = rate_min_secs.max(0.05);
    }
    if let Some(notify_radius_mi) = file.notify_radius_mi {
        target.notify_radius_mi = notify_radius_mi.max(0.1);
    }
    if let Some(overpass_mi) = file.overpass_mi {
        target.overpass_mi = overpass_mi.max(0.05);
    }
    if let Some(notify_cooldown_secs) = file.notify_cooldown_secs {
        target.notify_cooldown_secs = notify_cooldown_secs.max(10);
    }
    if let Some(altitude_trend_arrows) = file.altitude_trend_arrows {
        target.altitude_trend_arrows = altitude_trend_arrows;
    }
    if let Some(column_cache) = file.column_cache {
        target.column_cache = column_cache;
    }
    if let Some(track_arrows) = file.track_arrows {
        target.track_arrows = track_arrows;
    }
    if let Some(flags_enabled) = file.flags_enabled {
        target.flags_enabled = flags_enabled;
    }
    if let Some(flag_style) = file.flag_style {
        target.flag_style = flag_style;
    }
    if let Some(demo_mode) = file.demo_mode {
        target.demo_mode = demo_mode;
    }
    if let Some(stats_metric_1) = file.stats_metric_1 {
        target.stats_metric_1 = stats_metric_1;
    }
    if let Some(stats_metric_2) = file.stats_metric_2 {
        target.stats_metric_2 = stats_metric_2;
    }
    if let Some(stats_metric_3) = file.stats_metric_3 {
        target.stats_metric_3 = stats_metric_3;
    }
    if let Some(role_enabled) = file.role_enabled {
        target.role_enabled = role_enabled;
    }
    if let Some(role_highlight) = file.role_highlight {
        target.role_highlight = role_highlight;
    }
}

pub fn active_url_templates(config: &Config) -> Vec<String> {
    let templates = if config.url_templates.is_empty() {
        config
            .url_template
            .as_ref()
            .map(|template| vec![template.clone()])
            .unwrap_or_default()
    } else {
        config.url_templates.clone()
    };
    templates
        .into_iter()
        .map(|template| template.trim().to_string())
        .filter(|template| !template.is_empty())
        .collect()
}

pub fn initial_fetch_urls(config: &Config) -> Result<Vec<String>> {
    let templates = active_url_templates(config);
    if !templates.is_empty() {
        let (Some(lat), Some(lon)) = (config.site_lat, config.site_lon) else {
            return Err(anyhow!(
                "url_template/url_templates require site_lat and site_lon"
            ));
        };
        return Ok(render_url_templates(
            &templates,
            lat,
            lon,
            config.radar_range_nm.max(1.0),
        ));
    }

    Ok(static_urls(config))
}

pub fn render_url_templates(
    templates: &[String],
    lat: f64,
    lon: f64,
    range_nm: f64,
) -> Vec<String> {
    templates
        .iter()
        .map(|template| render_url_template(template, lat, lon, range_nm))
        .filter(|url| !url.trim().is_empty())
        .collect()
}

pub fn render_url_template(template: &str, lat: f64, lon: f64, range_nm: f64) -> String {
    let lat_text = format!("{lat:.6}");
    let lon_text = format!("{lon:.6}");
    let range_text = format_range_nm(range_nm.max(1.0));
    template
        .replace("{lat}", &lat_text)
        .replace("{lon}", &lon_text)
        .replace("{range_nm}", &range_text)
        .replace("{range}", &range_text)
        .replace("{zoom}", &range_text)
}

fn format_range_nm(value: f64) -> String {
    if (value.fract()).abs() < 0.000001 {
        format!("{value:.0}")
    } else {
        let text = format!("{value:.3}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn normalize_urls(config: &mut Config) {
    config.urls = static_urls(config);
    if let Some(first) = config.urls.first() {
        config.url = first.clone();
    }
    if let Some(template) = config.url_template.as_ref() {
        if template.trim().is_empty() {
            config.url_template = None;
        }
    }
    config.url_templates = config
        .url_templates
        .iter()
        .map(|template| template.trim().to_string())
        .filter(|template| !template.is_empty())
        .collect();
}

fn static_urls(config: &Config) -> Vec<String> {
    let mut urls: Vec<String> = config
        .urls
        .iter()
        .map(|url| url.trim().to_string())
        .filter(|url| !url.is_empty())
        .collect();
    let primary = config.url.trim();
    if urls.is_empty() {
        if !primary.is_empty() {
            urls.push(primary.to_string());
        }
    } else if !primary.is_empty() && urls.first().map(|url| url.as_str()) != Some(primary) {
        urls[0] = primary.to_string();
    }
    urls
}

fn split_list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .collect()
}

fn print_help() {
    println!("adsb-tui");
    println!(
        "Usage: adsb-tui [--url URL] [--url-template TEMPLATE] [--refresh SECONDS] [--insecure]"
    );
    println!("       [--allow-http] [--allow-insecure]");
    println!("       [--filter TEXT] [--favorite HEX] [--favorites-file PATH] [--config PATH]");
    println!("       [--api-key KEY] [--api-key-header NAME]");
    println!("       [--watchlist] [--no-watchlist] [--watchlist-file PATH]");
    println!("       [--log] [--no-log] [--log-level LEVEL] [--log-file PATH]");
    println!("       [--stale SECONDS] [--hide-stale] [--show-stale] [--low-nic N] [--low-nac N]");
    println!(
        "       [--trail N] [--layout full|compact|radar] [--theme default|color|amber|ocean|matrix|mono]"
    );
    println!("       [--demo-mode] [--no-demo-mode]");
    println!("       [--radar-range-nm NM] [--radar-aspect RATIO] [--radar-renderer canvas|ascii]");
    println!("       [--radar-blip dot|block|plane]");
    println!("       [--radar-labels] [--no-radar-labels]");
    println!("       [--site-lat LAT] [--site-lon LON] [--site-alt-m METERS]");
    println!("       [--route-base URL] [--route-ttl SECS] [--route-refresh SECS]");
    println!("       [--route-batch N] [--route-timeout SECS] [--route-disable]");
    println!("       [--route-mode tar1090|routeset] [--route-path PATH]");
    println!("       [--ui-fps FPS] [--smooth] [--no-smooth] [--smooth-merge] [--no-smooth-merge]");
    println!("       [--rate-window-ms MS] [--rate-min-secs SECS]");
    println!("       [--notify-mi MILES] [--overpass-mi MILES] [--notify-cooldown SECS]");
    println!("       [--column-cache] [--no-column-cache]");
    println!("       [--track-arrows] [--no-track-arrows]");
    println!("       [--flag-style emoji|text|none]");
    println!("       [--alt-arrows] [--no-alt-arrows]");
    println!("       [--stats-metric-1 NAME] [--stats-metric-2 NAME] [--stats-metric-3 NAME]");
    println!("Config: --config/ADSB_CONFIG override the config path");
    println!("Config: otherwise reads existing ./adsb-tui.toml, then XDG config");
    println!("Config: default path is $XDG_CONFIG_HOME/ads-b-tui/adsb-tui.toml");
    println!("Config: radar_aspect = 0 (default) derives the radar aspect from the terminal");
    println!("        size for standard 2:1 cells. Set a positive ratio for manual scaling.");
    println!("Data: relative favorites, watchlist, and log paths resolve under XDG data");
    println!("Environment: ADSB_URL overrides the primary URL");
    println!("Environment: ADSB_URLS sets comma-separated fallback URLs");
    println!("Environment: ADSB_URL_TEMPLATE/TEMPLATES configure dynamic point feed URLs");
    println!("Environment: ADSB_INSECURE=1 enables invalid TLS certs");
    println!("Environment: ADSB_ALLOW_HTTP=1 allows http:// URLs");
    println!("Environment: ADSB_ALLOW_INSECURE=1 allows --insecure");
    println!("Environment: ADSB_CONFIG overrides config path");
    println!("Environment: XDG_CONFIG_HOME/XDG_DATA_HOME override default config/data roots");
    println!("Environment: ADSB_TRAIL_LEN sets radar trail length");
    println!("Environment: ADSB_HIDE_STALE filters stale aircraft from the table");
    println!("Environment: ADSB_FAVORITES_FILE sets favorites path");
    println!("Environment: ADSB_API_KEY/ADSB_API_KEY_HEADER configure API auth header");
    println!("Environment: ADSB_WATCHLIST_ENABLED/FILE configure watchlist loading");
    println!("Environment: ADSB_LOG_ENABLED/LEVEL/FILE configure logging");
    println!("Environment: ADSB_SITE_LAT/LON/ALT_M set receiver location");
    println!("Environment: ADSB_ROUTE_* configure route lookups");
    println!("Environment: ADSB_UI_FPS ADSB_SMOOTH ADSB_SMOOTH_MERGE control smoothing");
    println!("Environment: ADSB_RATE_WINDOW_MS ADSB_RATE_MIN_SECS control msg rate smoothing");
    println!("Environment: ADSB_NOTIFY_MI ADSB_OVERPASS_MI ADSB_NOTIFY_COOLDOWN control proximity alerts");
    println!("Environment: ADSB_RADAR_RANGE_NM/ASPECT/RENDERER/BLIP control radar display");
    println!("Environment: ADSB_RADAR_LABELS toggles radar blip labels");
    println!("Environment: ADSB_ALT_TREND toggles altitude trend arrows");
    println!("Environment: ADSB_COLUMN_CACHE toggles column width cache");
    println!("Environment: ADSB_TRACK_ARROWS toggles track direction arrows");
    println!("Environment: ADSB_FLAG_STYLE sets flag rendering mode");
    println!("Environment: ADSB_DEMO_MODE toggles demo mode");
    println!("Environment: ADSB_STATS_METRIC_1/2/3 control stats metrics");
    println!("Keys: q quit | up/down move | s sort | / filter | f favorite | m columns | ? help");
    println!("      t theme | l layout | R radar | b labels | +/- zoom | Shift+arrows pan");
    println!("      e export csv | E export json");
    println!("      C config editor");
}

fn validate_security(config: &Config) -> Result<()> {
    for url in initial_fetch_urls(config)? {
        let trimmed = url.trim();
        if trimmed.to_ascii_lowercase().starts_with("http://") && !config.allow_http {
            return Err(anyhow!(
                "Refusing insecure http URL (set allow_http=true or ADSB_ALLOW_HTTP=1 to override)"
            ));
        }
    }
    if config.insecure && !config.allow_insecure {
        return Err(anyhow!(
            "Refusing --insecure without explicit allow_insecure=true or ADSB_ALLOW_INSECURE=1"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_file(name: &str) -> PathBuf {
        let mut dir = std::env::temp_dir();
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        dir.push(format!("adsb-tui-config-test-{suffix}"));
        let _ = fs::create_dir_all(&dir);
        dir.push(name);
        dir
    }

    fn temp_dir(name: &str) -> PathBuf {
        let mut dir = std::env::temp_dir();
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        dir.push(format!("adsb-tui-config-test-{suffix}-{name}"));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn base_config() -> Config {
        Config {
            url: DEFAULT_URL.to_string(),
            urls: vec![DEFAULT_URL.to_string()],
            url_template: None,
            url_templates: Vec::new(),
            refresh: Duration::from_secs(DEFAULT_REFRESH_SECS),
            insecure: false,
            allow_http: DEFAULT_ALLOW_HTTP,
            allow_insecure: false,
            config_path: PathBuf::from("adsb-tui.toml"),
            stale_secs: DEFAULT_STALE_SECS,
            hide_stale: DEFAULT_HIDE_STALE,
            low_nic: DEFAULT_LOW_NIC,
            low_nac: DEFAULT_LOW_NAC,
            trail_len: DEFAULT_TRAIL_LEN,
            favorites: Vec::new(),
            favorites_file: DEFAULT_FAVORITES_FILE.to_string(),
            watchlist_enabled: DEFAULT_WATCHLIST_ENABLED,
            watchlist_file: DEFAULT_WATCHLIST_FILE.to_string(),
            api_key: String::new(),
            api_key_header: DEFAULT_API_KEY_HEADER.to_string(),
            log_enabled: false,
            log_level: "info".to_string(),
            log_file: "adsb-tui.log".to_string(),
            filter: String::new(),
            layout: "full".to_string(),
            theme: "default".to_string(),
            radar_range_nm: DEFAULT_RADAR_RANGE_NM,
            radar_aspect: DEFAULT_RADAR_ASPECT,
            radar_renderer: DEFAULT_RADAR_RENDERER.to_string(),
            radar_labels: DEFAULT_RADAR_LABELS,
            radar_blip: DEFAULT_RADAR_BLIP.to_string(),
            site_lat: None,
            site_lon: None,
            site_alt_m: None,
            route_enabled: true,
            route_base: DEFAULT_ROUTE_BASE.to_string(),
            route_ttl_secs: DEFAULT_ROUTE_TTL_SECS,
            route_refresh_secs: DEFAULT_ROUTE_REFRESH_SECS,
            route_batch: DEFAULT_ROUTE_BATCH,
            route_timeout_secs: DEFAULT_ROUTE_TIMEOUT_SECS,
            route_mode: DEFAULT_ROUTE_MODE.to_string(),
            route_path: DEFAULT_ROUTE_PATH.to_string(),
            ui_fps: DEFAULT_UI_FPS,
            smooth_mode: DEFAULT_SMOOTH_MODE,
            smooth_merge: DEFAULT_SMOOTH_MERGE,
            rate_window_ms: DEFAULT_RATE_WINDOW_MS,
            rate_min_secs: DEFAULT_RATE_MIN_SECS,
            notify_radius_mi: DEFAULT_NOTIFY_RADIUS_MI,
            overpass_mi: DEFAULT_OVERPASS_MI,
            notify_cooldown_secs: DEFAULT_NOTIFY_COOLDOWN_SECS,
            altitude_trend_arrows: DEFAULT_ALTITUDE_TREND_ARROWS,
            column_cache: DEFAULT_COLUMN_CACHE,
            track_arrows: DEFAULT_TRACK_ARROWS,
            flags_enabled: DEFAULT_FLAGS_ENABLED,
            flag_style: DEFAULT_FLAG_STYLE.to_string(),
            demo_mode: DEFAULT_DEMO_MODE,
            stats_metric_1: DEFAULT_STATS_METRIC_1.to_string(),
            stats_metric_2: DEFAULT_STATS_METRIC_2.to_string(),
            stats_metric_3: DEFAULT_STATS_METRIC_3.to_string(),
            role_enabled: DEFAULT_ROLE_ENABLED,
            role_highlight: DEFAULT_ROLE_HIGHLIGHT,
        }
    }

    #[test]
    fn default_allows_http_url() {
        let cfg = base_config();
        assert!(validate_security(&cfg).is_ok());
    }

    #[test]
    fn http_url_rejected_when_disabled() {
        let mut cfg = base_config();
        cfg.allow_http = false;
        let err = validate_security(&cfg).unwrap_err();
        assert!(err.to_string().contains("Refusing insecure http URL"));
    }

    #[test]
    fn url_template_rendering_uses_aliases() {
        let url = render_url_template(
            "https://example.test/{lat}/{lon}/{range_nm}/{range}/{zoom}",
            26.1234567,
            -80.7654321,
            12.5,
        );
        assert_eq!(
            url,
            "https://example.test/26.123457/-80.765432/12.5/12.5/12.5"
        );
    }

    #[test]
    fn url_templates_require_site_coordinates() {
        let mut cfg = base_config();
        cfg.url_template = Some("https://example.test/{lat}/{lon}/{range_nm}".to_string());
        let err = validate_security(&cfg).unwrap_err();
        assert!(err.to_string().contains("require site_lat and site_lon"));
    }

    #[test]
    fn url_templates_take_precedence_over_static_urls() {
        let mut cfg = base_config();
        cfg.url = "http://static.test/data.json".to_string();
        cfg.urls = vec![cfg.url.clone()];
        cfg.url_template = Some("https://example.test/{lat}/{lon}/{range_nm}".to_string());
        cfg.site_lat = Some(26.0);
        cfg.site_lon = Some(-80.0);
        cfg.radar_range_nm = 25.0;

        let urls = initial_fetch_urls(&cfg).unwrap();
        assert_eq!(urls, vec!["https://example.test/26.000000/-80.000000/25"]);
    }

    #[test]
    fn xdg_config_home_sets_default_config_path() {
        let xdg_config_home = temp_dir("xdg-config");
        let home = temp_dir("home");
        let paths = PathEnv {
            xdg_config_home: Some(xdg_config_home.clone()),
            xdg_data_home: None,
            home: Some(home),
        };

        assert_eq!(
            default_config_path_from_env(&paths),
            xdg_config_home.join(APP_DIR_NAME).join(DEFAULT_CONFIG_FILE)
        );
        let _ = fs::remove_dir_all(xdg_config_home);
    }

    #[test]
    fn home_sets_default_config_path_when_xdg_config_home_missing() {
        let home = temp_dir("home");
        let paths = PathEnv {
            xdg_config_home: None,
            xdg_data_home: None,
            home: Some(home.clone()),
        };

        assert_eq!(
            default_config_path_from_env(&paths),
            home.join(".config")
                .join(APP_DIR_NAME)
                .join(DEFAULT_CONFIG_FILE)
        );
        let _ = fs::remove_dir_all(home);
    }

    #[test]
    fn xdg_data_home_sets_default_data_dir() {
        let xdg_data_home = temp_dir("xdg-data");
        let home = temp_dir("home");
        let paths = PathEnv {
            xdg_config_home: None,
            xdg_data_home: Some(xdg_data_home.clone()),
            home: Some(home),
        };

        assert_eq!(
            default_data_dir_from_env(&paths),
            xdg_data_home.join(APP_DIR_NAME)
        );
        let _ = fs::remove_dir_all(xdg_data_home);
    }

    #[test]
    fn home_sets_default_data_dir_when_xdg_data_home_missing() {
        let home = temp_dir("home");
        let paths = PathEnv {
            xdg_config_home: None,
            xdg_data_home: None,
            home: Some(home.clone()),
        };

        assert_eq!(
            default_data_dir_from_env(&paths),
            home.join(".local/share").join(APP_DIR_NAME)
        );
        let _ = fs::remove_dir_all(home);
    }

    #[test]
    fn existing_local_config_wins_over_xdg_default_config() {
        let current_dir = temp_dir("cwd");
        let xdg_config_home = temp_dir("xdg-config");
        let local_config = current_dir.join(DEFAULT_CONFIG_FILE);
        let xdg_config = xdg_config_home.join(APP_DIR_NAME).join(DEFAULT_CONFIG_FILE);
        fs::create_dir_all(xdg_config.parent().unwrap()).unwrap();
        fs::write(&local_config, "url = \"http://local.test/data.json\"\n").unwrap();
        fs::write(&xdg_config, "url = \"http://xdg.test/data.json\"\n").unwrap();
        let paths = PathEnv {
            xdg_config_home: Some(xdg_config_home.clone()),
            xdg_data_home: None,
            home: None,
        };

        let resolved = resolve_config_path(None, None, &paths, &current_dir);

        assert_eq!(resolved.path, local_config);
        assert!(!resolved.required);
        let _ = fs::remove_dir_all(current_dir);
        let _ = fs::remove_dir_all(xdg_config_home);
    }

    #[test]
    fn missing_default_config_uses_xdg_path_for_future_saves() {
        let current_dir = temp_dir("cwd");
        let xdg_config_home = temp_dir("xdg-config");
        let paths = PathEnv {
            xdg_config_home: Some(xdg_config_home.clone()),
            xdg_data_home: None,
            home: None,
        };

        let resolved = resolve_config_path(None, None, &paths, &current_dir);

        assert_eq!(
            resolved.path,
            xdg_config_home.join(APP_DIR_NAME).join(DEFAULT_CONFIG_FILE)
        );
        assert!(!resolved.required);
        let _ = fs::remove_dir_all(current_dir);
        let _ = fs::remove_dir_all(xdg_config_home);
    }

    #[test]
    fn relative_data_files_resolve_under_xdg_data_dir() {
        let xdg_data_home = temp_dir("xdg-data");
        let paths = PathEnv {
            xdg_config_home: None,
            xdg_data_home: Some(xdg_data_home.clone()),
            home: None,
        };
        let mut cfg = base_config();
        cfg.favorites_file = "favorites.txt".to_string();
        cfg.watchlist_file = "watch/watchlist.toml".to_string();
        cfg.log_file = "logs/adsb.log".to_string();

        resolve_data_file_paths(&mut cfg, &paths);

        let data_dir = xdg_data_home.join(APP_DIR_NAME);
        assert_eq!(
            PathBuf::from(cfg.favorites_file),
            data_dir.join("favorites.txt")
        );
        assert_eq!(
            PathBuf::from(cfg.watchlist_file),
            data_dir.join("watch/watchlist.toml")
        );
        assert_eq!(PathBuf::from(cfg.log_file), data_dir.join("logs/adsb.log"));
        let _ = fs::remove_dir_all(xdg_data_home);
    }

    #[test]
    fn absolute_data_file_paths_are_preserved() {
        let xdg_data_home = temp_dir("xdg-data");
        let paths = PathEnv {
            xdg_config_home: None,
            xdg_data_home: Some(xdg_data_home.clone()),
            home: None,
        };
        let favorites = temp_file("favorites.txt");
        let watchlist = temp_file("watchlist.toml");
        let log = temp_file("adsb.log");
        let mut cfg = base_config();
        cfg.favorites_file = favorites.to_string_lossy().into_owned();
        cfg.watchlist_file = watchlist.to_string_lossy().into_owned();
        cfg.log_file = log.to_string_lossy().into_owned();

        resolve_data_file_paths(&mut cfg, &paths);

        assert_eq!(PathBuf::from(cfg.favorites_file), favorites);
        assert_eq!(PathBuf::from(cfg.watchlist_file), watchlist);
        assert_eq!(PathBuf::from(cfg.log_file), log);
        let _ = fs::remove_dir_all(xdg_data_home);
    }

    #[test]
    fn load_file_config_parses_values() {
        let path = temp_file("config.toml");
        let content = r#"
url = "http://example.test/data.json"
url_template = "https://api.example.test/point/{lat}/{lon}/{range_nm}"
url_templates = ["https://api.example.test/point/{lat}/{lon}/{range_nm}", "https://backup.example.test/point/{lat}/{lon}/{zoom}"]
refresh_secs = 3
api_key = "abc123"
api_key_header = "api-auth"
log_enabled = true
log_level = "debug"
log_file = "adsb-tui.log"
watchlist_enabled = false
watchlist_file = "custom-watch.toml"
hide_stale = true
flag_style = "text"
demo_mode = true
radar_range_nm = 250.0
radar_aspect = 1.2
radar_renderer = "ascii"
radar_labels = true
radar_blip = "block"
role_enabled = false
role_highlight = false
"#;
        fs::write(&path, content).unwrap();
        let cfg = load_file_config(&path).unwrap().unwrap();
        assert_eq!(cfg.url.as_deref(), Some("http://example.test/data.json"));
        assert_eq!(
            cfg.url_template.as_deref(),
            Some("https://api.example.test/point/{lat}/{lon}/{range_nm}")
        );
        assert_eq!(cfg.url_templates.as_ref().map(|v| v.len()), Some(2));
        assert_eq!(cfg.refresh_secs, Some(3));
        assert_eq!(cfg.api_key.as_deref(), Some("abc123"));
        assert_eq!(cfg.api_key_header.as_deref(), Some("api-auth"));
        assert_eq!(cfg.log_enabled, Some(true));
        assert_eq!(cfg.log_level.as_deref(), Some("debug"));
        assert_eq!(cfg.log_file.as_deref(), Some("adsb-tui.log"));
        assert_eq!(cfg.watchlist_enabled, Some(false));
        assert_eq!(cfg.watchlist_file.as_deref(), Some("custom-watch.toml"));
        assert_eq!(cfg.hide_stale, Some(true));
        assert_eq!(cfg.flag_style.as_deref(), Some("text"));
        assert_eq!(cfg.demo_mode, Some(true));
        assert_eq!(cfg.radar_range_nm, Some(250.0));
        assert_eq!(cfg.radar_aspect, Some(1.2));
        assert_eq!(cfg.radar_renderer.as_deref(), Some("ascii"));
        assert_eq!(cfg.radar_labels, Some(true));
        assert_eq!(cfg.radar_blip.as_deref(), Some("block"));
        assert_eq!(cfg.role_enabled, Some(false));
        assert_eq!(cfg.role_highlight, Some(false));
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(path.parent().unwrap());
    }

    #[test]
    fn apply_file_config_overrides_and_clamps() {
        let mut cfg = base_config();
        let file = FileConfig {
            route_batch: Some(0),
            url_template: Some("https://example.test/{lat}/{lon}/{range}".to_string()),
            url_templates: Some(vec!["https://backup.test/{lat}/{lon}/{zoom}".to_string()]),
            rate_window_ms: Some(10),
            notify_cooldown_secs: Some(2),
            api_key: Some("key".to_string()),
            api_key_header: Some("x-api-key".to_string()),
            log_enabled: Some(true),
            log_level: Some("trace".to_string()),
            log_file: Some("trace.log".to_string()),
            watchlist_enabled: Some(false),
            watchlist_file: Some("wl.toml".to_string()),
            hide_stale: Some(true),
            flag_style: Some("none".to_string()),
            demo_mode: Some(true),
            radar_range_nm: Some(300.0),
            radar_aspect: Some(0.1),
            radar_renderer: Some("ascii".to_string()),
            radar_labels: Some(true),
            radar_blip: Some("plane".to_string()),
            role_enabled: Some(false),
            role_highlight: Some(false),
            ..Default::default()
        };
        apply_file_config(&mut cfg, file);
        assert_eq!(
            cfg.url_template.as_deref(),
            Some("https://example.test/{lat}/{lon}/{range}")
        );
        assert_eq!(cfg.url_templates.len(), 1);
        assert_eq!(cfg.route_batch, 1);
        assert_eq!(cfg.rate_window_ms, 50);
        assert_eq!(cfg.notify_cooldown_secs, 10);
        assert_eq!(cfg.api_key, "key");
        assert_eq!(cfg.api_key_header, "x-api-key");
        assert!(cfg.log_enabled);
        assert_eq!(cfg.log_level, "trace");
        assert_eq!(cfg.log_file, "trace.log");
        assert!(!cfg.watchlist_enabled);
        assert_eq!(cfg.watchlist_file, "wl.toml");
        assert!(cfg.hide_stale);
        assert_eq!(cfg.flag_style, "none");
        assert!(cfg.demo_mode);
        assert_eq!(cfg.radar_range_nm, 300.0);
        assert_eq!(cfg.radar_aspect, 0.2);
        assert_eq!(cfg.radar_renderer, "ascii");
        assert!(cfg.radar_labels);
        assert_eq!(cfg.radar_blip, "plane");
        assert!(!cfg.role_enabled);
        assert!(!cfg.role_highlight);
    }

    #[test]
    fn radar_aspect_zero_selects_auto_and_is_never_clamped() {
        assert_eq!(DEFAULT_RADAR_ASPECT, 0.0);

        let mut cfg = base_config();
        cfg.radar_aspect = DEFAULT_RADAR_ASPECT;
        apply_file_config(
            &mut cfg,
            FileConfig {
                radar_aspect: Some(0.0),
                ..Default::default()
            },
        );
        assert_eq!(cfg.radar_aspect, 0.0);

        assert_eq!(sanitize_radar_aspect(0.0), 0.0);
        assert_eq!(sanitize_radar_aspect(-1.0), 0.0);
        assert_eq!(sanitize_radar_aspect(f64::INFINITY), 0.0);
        assert_eq!(sanitize_radar_aspect(0.1), MIN_RADAR_ASPECT);
        assert_eq!(sanitize_radar_aspect(1.5), 1.5);
    }
}
