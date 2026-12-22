# Configuration Guide

This guide explains all configuration options available in ADS-B TUI.

## Configuration File Location

ADS-B TUI looks for configuration in the following locations (in order of priority):

1. The path passed with `--config`
2. The path set with `ADSB_CONFIG`
3. Existing `adsb-tui.toml` in the current working directory, for compatibility with older installs
4. `$XDG_CONFIG_HOME/ads-b-tui/adsb-tui.toml`
5. `$HOME/.config/ads-b-tui/adsb-tui.toml` when `XDG_CONFIG_HOME` is unset
6. `./.config/ads-b-tui/adsb-tui.toml` when neither environment variable is set, which can happen on Windows
7. Default values (built into the application)

### Editing in the terminal

Press `C` to open the editor. Use the arrow keys to select a field and Enter to edit it. Ctrl+U clears the current value. Enter applies your changes and Esc cancels the edit. Press Ctrl+S to save while editing, or `w` or `S` from the settings list. Closing the list with Esc also saves pending changes. Restart the application to apply the saved configuration.

## Basic Configuration

Create a file named `adsb-tui.toml` in the XDG config directory with your settings:

```toml
# ADS-B data source URL (required)
url = "http://your-adsb-receiver:8080/data/aircraft.json"

# Optional dynamic point-feed template. Runtime zoom/pan controls replace
# {lat}, {lon}, and {range_nm}; {range} and {zoom} are aliases for range_nm.
# url_template = "https://api.airplanes.live/v2/point/{lat}/{lon}/{range_nm}"

# Refresh interval in seconds (0 = fast refresh, clamped to 200ms)
refresh_secs = 1

# Allow insecure HTTPS connections
insecure = false

# Allow http:// URLs (explicit override)
allow_http = true
```

## Complete Configuration Reference

### Data Source Settings

| Setting | Type | Default | Description |
| --- | --- | --- | --- |
| `url` | string | *required* | URL of your ADS-B data source |
| `url_template` | string | unset | Dynamic point-feed URL template using `{lat}`, `{lon}`, and `{range_nm}` |
| `url_templates` | array | unset | Dynamic fallback URL templates; takes precedence over `url_template` |
| `refresh_secs` | number | 2 | How often to fetch new data (0 = fast refresh, clamped to 200ms) |
| `insecure` | boolean | false | Allow self-signed SSL certificates |
| `allow_http` | boolean | true | Allow http:// URLs |
| `allow_insecure` | boolean | false | Allow --insecure |
| `stale_secs` | number | 60 | Mark aircraft as stale after this many seconds |
| `hide_stale` | boolean | false | Hide stale aircraft from the table |

**API keys:** Use environment variables `ADSB_API_KEY` and `ADSB_API_KEY_HEADER` (recommended). The in-app config editor does not persist `api_key` to disk.

### Data Quality Settings

| Setting | Type | Default | Description |
| --- | --- | --- | --- |
| `low_nic` | number | 5 | Minimum Navigation Integrity Category |
| `low_nac` | number | 8 | Minimum Navigation Accuracy Category |

### Display Settings

| Setting | Type | Default | Description |
| --- | --- | --- | --- |
| `flags_enabled` | boolean | true | Show country flags for aircraft |
| `flag_style` | string | "emoji" | Flag style ("emoji", "text", "none") |
| `demo_mode` | boolean | false | Hide location values (distance/bearing/site alt, aircraft lat/lon, trail coords) |
| `trail_len` | number | 6 | Length of aircraft trail lines |
| `radar_range_nm` | number | 200.0 | Outer ring and point-feed radius in nautical miles, adjusted with `+` and `-` |
| `radar_aspect` | number | 0 | Automatic scaling at 0. Positive values set the Y/X scale manually, with a minimum of 0.2. |
| `radar_renderer` | string | "canvas" | Radar renderer ("canvas", "ascii") |
| `radar_labels` | boolean | false | Show labels above radar blips (full radar layout) |
| `radar_blip` | string | "dot" | Blip style ("dot", "block", "plane") |
| `ui_fps` | number | 60 | UI refresh rate in frames per second |
| `smooth_mode` | boolean | true | Enable smooth scrolling |
| `altitude_trend_arrows` | boolean | true | Show altitude trend arrows |
| `track_arrows` | boolean | true | Show track direction arrows |
| `role_enabled` | boolean | true | Enable role classification and role display in details |
| `role_highlight` | boolean | true | Highlight rows for classified roles (requires `role_enabled`) |

#### Radar scale and coverage

Automatic scaling assumes terminal cells are twice as tall as they are wide. The canvas rings mark 25%, 50%, 75% and 100% of the active range. At 200 nm, the rings stay at 50, 100, 150 and 200 nm as you resize the terminal. ASCII mode uses the same area without drawing rings.

Both renderers show aircraft anywhere in the panel, including corners beyond the outer ring. Arrow keys select aircraft within that rectangle. Resizing does not expand the radius requested from point feeds, so some feeds may have no aircraft outside the ring.

If your saved config includes `radar_aspect = 1.0`, set it to `0` or remove the setting to use automatic scaling. The same option is available as `--radar-aspect` and `ADSB_RADAR_ASPECT`.

### Route Settings

| Setting | Type | Default | Description |
| --- | --- | --- | --- |
| `route_enabled` | boolean | true | Enable flight route display |
| `route_base` | string | "<https://api.airplanes.live>" | Route data API base URL |
| `route_mode` | string | "routeset" | Route data mode ("routeset" for airplanes.live/adsb.lol, "tar1090" for local JSON) |
| `route_path` | string | "tar1090/data/routes.json" | Route data path |
| `route_ttl_secs` | number | 3600 | Route cache time-to-live |
| `route_refresh_secs` | number | 15 | Route refresh interval |
| `route_batch` | number | 20 | Batch size for route requests |
| `route_timeout_secs` | number | 6 | Route request timeout |

Default route queries use the airplanes.live routeset endpoint. To fall back to adsb.lol, set `route_base` to `"https://api.adsb.lol"` and keep `route_mode = "routeset"`.

### File Settings

| Setting | Type | Default | Description |
| --- | --- | --- | --- |
| `favorites_file` | string | "adsb-favorites.txt" | Path to favorites file |
| `watchlist_file` | string | "adsb-watchlist.toml" | Path to watchlist file |
| `log_file` | string | "adsb-tui.log" | Log output file path |
| `filter` | string | "" | Aircraft filter expression |

Relative `favorites_file`, `watchlist_file`, and `log_file` paths resolve under `$XDG_DATA_HOME/ads-b-tui`, or `$HOME/.local/share/ads-b-tui` when `XDG_DATA_HOME` is unset. Use absolute paths to opt out.

### UI Layout Settings

| Setting | Type | Default | Description |
| --- | --- | --- | --- |
| `layout` | string | "full" | UI layout mode ("full", "compact", "radar", "perf") |
| `theme` | string | "default" | Color theme ("default", "color", "amber", "ocean", "matrix", "mono") |

### Performance Settings

| Setting | Type | Default | Description |
| --- | --- | --- | --- |
| `column_cache` | boolean | true | Cache column calculations |
| `rate_window_ms` | number | 500 | Rate calculation window |
| `rate_min_secs` | number | 0.4 | Minimum rate interval |

### Notification Settings

| Setting | Type | Default | Description |
| --- | --- | --- | --- |
| `notify_radius_mi` | number | 10.0 | Notification radius in miles |
| `overpass_mi` | number | 0.5 | Overpass distance threshold |
| `notify_cooldown_secs` | number | 120 | Notification cooldown period |

### Location Settings

| Setting | Type | Default | Description |
| --- | --- | --- | --- |
| `site_lat` | number | *required* | Your location latitude |
| `site_lon` | number | *required* | Your location longitude |
| `site_alt_m` | number | *required* | Your location altitude in meters |
| `log_enabled` | boolean | false | Enable logging to file |
| `log_level` | string | "info" | Logging level (trace/debug/info/warn/error) |

## Example Configurations

### Basic Local Setup

```toml
url = "http://localhost:8080/data/aircraft.json"
refresh_secs = 2
allow_http = true
flags_enabled = true
flag_style = "emoji"
demo_mode = false
site_lat = 40.7128
site_lon = -74.0060
site_alt_m = 10.0
```

### ADS-B Exchange Setup

Set your API key in the environment (recommended):
`ADSB_API_KEY=YOUR_API_KEY ADSB_API_KEY_HEADER=api-auth`

```toml
url = "https://adsbexchange.com/api/aircraft/json/"
refresh_secs = 1
insecure = false
log_enabled = true
log_level = "debug"
log_file = "adsb-tui.log"
flags_enabled = true
flag_style = "emoji"
demo_mode = false
route_enabled = true
site_lat = 51.5074
site_lon = -0.1278
site_alt_m = 25.0
```

### High-Performance Setup

```toml
url = "http://localhost:8080/data/aircraft.json"
refresh_secs = 0.5
allow_http = true
ui_fps = 120
smooth_mode = true
column_cache = true
flags_enabled = true
flag_style = "emoji"
demo_mode = false
route_enabled = true
site_lat = 37.7749
site_lon = -122.4194
site_alt_m = 50.0
```

## Command Line Overrides

You can override configuration values using command line arguments:

```bash
# Override URL and refresh rate
adsb-tui --url "http://example.com/data.json" --allow-http --refresh-secs 5

# Use a dynamic point feed controlled by radar zoom/pan keys
adsb-tui --url-template "https://api.airplanes.live/v2/point/{lat}/{lon}/{range_nm}" --site-lat 40.7128 --site-lon -74.0060

# Enable debug logging to file
adsb-tui --log --log-level debug --log-file adsb-tui.log

# Enable insecure connections
adsb-tui --insecure

# Set custom config file
adsb-tui --config my-config.toml
```

## Environment Variables

ADS-B TUI respects some environment variables:

- `ADSB_CONFIG` - Path to configuration file
- `ADSB_URL` - Data source URL (overrides config)
- `ADSB_URL_TEMPLATE` - Dynamic point-feed URL template
- `ADSB_URL_TEMPLATES` - Comma-separated dynamic fallback URL templates
- `XDG_CONFIG_HOME` - Root directory for default config discovery
- `XDG_DATA_HOME` - Root directory for relative favorites, watchlist, and log files
- `RUST_LOG` - Logging level (for debugging)

## Troubleshooting

### Common Issues

**"Connection refused" errors:**

- Check that your ADS-B receiver is running
- Verify the URL in your configuration
- Ensure firewall allows connections

**"No aircraft displayed":**

- Check `low_nic` and `low_nac` settings
- Verify your location coordinates are correct
- Check `stale_secs` setting

**Performance issues:**

- Increase `refresh_secs` to reduce load
- Decrease `ui_fps` if UI is laggy
- Enable `column_cache` for better performance

### Debug Mode

Enable debug logging to troubleshoot issues:

```bash
RUST_LOG=debug adsb-tui
```

This will show detailed information about data fetching, parsing, and UI updates.
