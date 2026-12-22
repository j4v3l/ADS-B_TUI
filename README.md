# ADS-B TUI

A modern, fast, and user-friendly terminal interface for tracking aircraft using ADS-B data. Display real-time flight information in a beautiful table format with country flags, routes, and more.

[![Build Status](https://github.com/j4v3l/ADS-B_TUI/workflows/CI/badge.svg)](https://github.com/j4v3l/ADS-B_TUI/actions)
[![License](https://img.shields.io/badge/License-ADS--B--TUI--Non--Commercial-blue.svg)](https://github.com/j4v3l/ADS-B_TUI/blob/main/LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.70%2B-orange.svg)](https://www.rust-lang.org/)
[![MSRV](https://img.shields.io/badge/MSRV-1.70-blue.svg)](https://github.com/j4v3l/adsb-tui)
[![GitHub Release](https://badgen.net/github/release/j4v3l/ADS-B_TUI)](https://github.com/j4v3l/ADS-B_TUI/releases/latest)
[![Downloads](https://badgen.net/github/assets-dl/j4v3l/ADS-B_TUI)](https://github.com/j4v3l/ADS-B_TUI/releases)
[![GitHub Stars](https://badgen.net/github/stars/j4v3l/ADS-B_TUI)](https://github.com/j4v3l/ADS-B_TUI/stargazers)

## 🖼️ Screenshots

**Board view (default layout)**
![Board view](assets/screenshots/board-view.png)

**Radar view**
![Radar view](assets/screenshots/radar-view.png)

**Aircraft details**
![Aircraft details](assets/screenshots/aircraft-details.png)

**Config menu**
![Config menu](assets/screenshots/config-menu.png)

**Help menu**
![Help menu](assets/screenshots/help-menu.png)

## ✨ Features

- **Real-time aircraft tracking** - Live ADS-B data from your receiver
- **Beautiful terminal UI** - Modern interface using Ratatui
- **Country flags** - Visual identification by aircraft registration
- **Flight routes** - Origin/destination information
- **Customizable columns** - Show/hide columns as needed
- **Favorites system** - Mark and track specific aircraft
- **Radar view** - Full-screen radar with sweep and optional labels
- **Export functionality** - Save data to CSV/JSON
- **Cross-platform** - Works on Windows, macOS, and Linux

## 🚀 Quick Start

### Development Environment Prerequisites

- **Rust** (latest stable version recommended)
- **ADS-B receiver** or access to an ADS-B data feed

### Installation

#### Option 1: Download Pre-built Binary

Choose your archive from the [latest release](https://github.com/j4v3l/ADS-B_TUI/releases/latest). Download `SHA256SUMS` alongside it and compare the checksum before extracting.

| Platform | Archive | Launch after extracting |
| --- | --- | --- |
| Windows x64 | `adsb-tui-windows-x64.zip` | `.\adsb-tui.exe` in PowerShell |
| Linux x64 | `adsb-tui-linux-x64.tar.gz` | `./adsb-tui` |
| macOS Apple Silicon | `adsb-tui-macos-arm64.tar.gz` | `./adsb-tui` |
| macOS Intel | `adsb-tui-macos-x64.tar.gz` | `./adsb-tui` |

On Windows, run `Get-FileHash .\adsb-tui-windows-x64.zip -Algorithm SHA256`. On Linux or macOS, use `shasum -a 256 adsb-tui-*.tar.gz`.

#### Option 2: Build from Source

```bash
# Clone the repository
git clone https://github.com/j4v3l/ADS-B_TUI.git
cd ADS-B_TUI

# Build in release mode
cargo build --release --locked

# The binary will be in target/release/adsb-tui
```

### Basic Usage

1. Launch the binary from a terminal and press `C` to open the configuration editor.
2. Select `url`, press Enter, then Ctrl+U to clear the old value. Type your receiver's aircraft JSON URL.
3. Press Enter to apply the edit, then `w` to save. Restart the app to use the new settings.

## 📖 Configuration

Create an `adsb-tui.toml` file at `$XDG_CONFIG_HOME/ads-b-tui/adsb-tui.toml`, or at `$HOME/.config/ads-b-tui/adsb-tui.toml` when `XDG_CONFIG_HOME` is unset. For compatibility, ADS-B TUI still reads an existing `./adsb-tui.toml` before the XDG config file.

```toml
# ADS-B data source URL
url = "http://your-adsb-receiver/data/aircraft.json"

# Dynamic point-feed template. When set, +/− and Shift+arrows update
# {lat}, {lon}, and {range_nm} before each fetch.
# url_template = "https://api.airplanes.live/v2/point/{lat}/{lon}/{range_nm}"

# Refresh interval in seconds (0 = fast refresh, clamped to 200ms)
refresh_secs = 1

# Allow insecure HTTPS connections
insecure = false

# Allow http:// URLs (explicit override)
allow_http = true

# Data staleness threshold in seconds
stale_secs = 60
hide_stale = false

# Enable logging
log_enabled = true
log_level = "info"
log_file = "adsb-tui.log"

# Minimum acceptable NIC (Navigation Integrity Category)
low_nic = 5

# Minimum acceptable NACp (Navigation Accuracy Category)
low_nac = 8

# Trail length for aircraft tracks
trail_len = 6

# Radar layout options
layout = "full" # full, compact, radar
radar_range_nm = 200.0
radar_aspect = 0 # 0 = auto, derived from the terminal size so circles stay round
radar_renderer = "canvas"
radar_labels = false
radar_blip = "block"

# Enable country flags
flags_enabled = true
flag_style = "emoji" # emoji, text, none

# Mask location-derived values for screenshots
demo_mode = false

# UI refresh rate in FPS
ui_fps = 60

# Smooth scrolling mode
smooth_mode = true

```

API keys: prefer `ADSB_API_KEY` / `ADSB_API_KEY_HEADER` env vars; the in-app config editor does not persist `api_key`.

Relative paths for `favorites_file`, `watchlist_file`, and `log_file` are stored under `$XDG_DATA_HOME/ads-b-tui`, or `$HOME/.local/share/ads-b-tui` when `XDG_DATA_HOME` is unset. Use absolute paths to opt out.

### Configuration Options

| Option | Description | Default |
| ------ | ----------- | ------- |
| `url` | ADS-B data source URL | Required |
| `url_template` | Dynamic ADS-B point-feed URL template using `{lat}`, `{lon}`, `{range_nm}` | unset |
| `url_templates` | Dynamic fallback URL templates; takes precedence over `url_template` | unset |
| `refresh_secs` | Data refresh interval (0 = fast refresh, clamped to 200ms) | 2 |
| `insecure` | Allow self-signed certificates | false |
| `allow_http` | Allow http:// URLs | true |
| `allow_insecure` | Allow --insecure | false |
| `stale_secs` | Mark data as stale after this many seconds | 60 |
| `hide_stale` | Hide stale aircraft from the table | false |
| `low_nic` | Minimum NIC value to display | 5 |
| `low_nac` | Minimum NACp value to display | 8 |
| `trail_len` | Aircraft trail length | 6 |
| `layout` | UI layout mode ("full", "compact", "radar") | "full" |
| `theme` | Color theme ("default", "color", "amber", "ocean", "matrix", "mono") | "default" |
| `radar_range_nm` | Outer ring and point-feed radius in nautical miles. The full panel can show aircraft beyond the ring. | 200.0 |
| `radar_aspect` | Radar Y-axis scale factor (0 = auto, derived from the terminal size) | 0 |
| `radar_renderer` | Radar renderer ("canvas", "ascii") | "canvas" |
| `radar_labels` | Show labels above radar blips (full radar layout) | false |
| `radar_blip` | Blip style ("dot", "block", "plane") | "dot" |
| `flags_enabled` | Show country flags | true |
| `flag_style` | Flag style ("emoji", "text", "none") | "emoji" |
| `demo_mode` | Hide location values (distance/bearing/site alt, aircraft lat/lon, trail coords) | false |
| `ui_fps` | UI refresh rate | 60 |
| `smooth_mode` | Enable smooth scrolling | true |
| `log_enabled` | Enable logging to file | false |
| `log_level` | Logging level (trace/debug/info/warn/error) | "info" |
| `log_file` | Log output file path | "adsb-tui.log" |

## 🎮 Controls

| Key | Action |
| --- | ------ |
| `↑/↓` | Navigate aircraft list |
| `s` | Toggle sort |
| `/` | Filter |
| `c` | Clear filter |
| `f` | Toggle favorite |
| `l` | Cycle layout (full/compact) |
| `R` | Jump to radar layout |
| `b` | Toggle radar labels |
| `+` / `-` | Zoom radar/feed range |
| `Shift` + `↑/↓/←/→` | Pan radar/feed center |
| `↑/↓/←/→` in radar view | Select nearest plotted aircraft in that direction |
| `m` | Columns menu |
| `w` | Watchlist |
| `t` | Toggle theme |
| `e` / `E` | Export CSV / JSON |
| `C` | Config editor |
| `q` | Quit application |
| `?` | Show help |

## 📝 Logging

ADS-B TUI includes comprehensive logging functionality for debugging and monitoring:

### Quick Start

```bash
# Enable logging with default settings
adsb-tui --log-enabled

# Enable debug logging to file
adsb-tui --log-enabled --log-level debug --log-file adsb-tui.log
```

### Log Levels

- `trace` - Most verbose, includes all internal operations
- `debug` - Detailed debugging information
- `info` - General information (default)
- `warn` - Warning messages
- `error` - Error messages only

### Environment Variables

```bash
# Override log level via environment
RUST_LOG=debug adsb-tui

# Or use ADS-B TUI specific variables
ADSB_LOG_ENABLED=1 ADSB_LOG_LEVEL=debug adsb-tui
```

### Log Output

Logs include timestamps, log levels, and structured information about:

- Network requests and responses
- Data parsing and processing
- UI state changes
- Error conditions and recovery
- Performance metrics

## 🛠️ Development

### Development Prerequisites

- Stable Rust (install via [rustup](https://rustup.rs/))
- Git

### Setup

```bash
# Clone the repository
git clone https://github.com/j4v3l/ADS-B_TUI.git
cd ADS-B_TUI
git switch dev

# Install development dependencies
cargo install cargo-watch cargo-edit cargo-audit

# Run in development mode with auto-reload
cargo watch -x run
```

### Development Commands

```bash
# Format code
cargo fmt

# Run linter
cargo clippy

# Run tests
cargo test

# Run all checks
just check

# Build release binary
just build-release
```

### Project Structure

```text
src/
├── main.rs      # Application entry point
├── app.rs       # Main application logic and state
├── ui.rs        # Terminal user interface
├── config.rs    # Configuration parsing
├── logging.rs   # Logging setup
├── model.rs     # Data models
├── net.rs       # Network fetching
├── radar.rs     # Radar rendering
├── routes.rs    # Flight route handling
├── export.rs    # Data export functionality
├── runtime.rs   # Event loop and task orchestration
├── storage.rs   # File storage operations
└── watchlist.rs # Watchlist management
```

## 📊 Data Sources

ADS-B TUI works with any ADS-B receiver that provides JSON data in the format used by [dump1090](https://github.com/flightaware/dump1090) or similar software.

### Popular ADS-B Receivers

- **dump1090** - The original ADS-B decoder
- **readsb** - Modern, fast ADS-B decoder
- **ADS-B Exchange** - Global flight tracking network
- **FlightAware** - Commercial flight tracking service

### Sample Data URLs

```text
# Local dump1090
http://localhost:8080/data/aircraft.json

# ADS-B Exchange (requires API key)
https://adsbexchange.com/api/aircraft/json/

# FlightAware (requires API key)
https://flightaware.com/live/api/
```

If you use `http://` sources, set `allow_http = true` or export `ADSB_ALLOW_HTTP=1`.

## 🤝 Contributing

We welcome contributions! Please see our [Contributing Guide](CONTRIBUTING.md) for details.

### Quick Start for Contributors

1. Fork the repository
2. Create a feature branch from `dev` and sign your commits.
3. Make your changes
4. Add tests for new functionality
5. Run the test suite: `cargo test`
6. Format your code: `cargo fmt`
7. Submit a pull request targeting `dev`.

## 🔒 Security

For security-related concerns, please see our [Security Policy](SECURITY.md).

## 📄 License

This project is licensed under the ADS-B TUI Non-Commercial License - see the [LICENSE](LICENSE) file for details.

**Important**: This license allows personal use with attribution but prohibits commercial use. For commercial licensing inquiries, please contact the author.

## 🙏 Acknowledgments

- [Willy Le Roy (@WLR86)](https://github.com/WLR86) contributed automatic radar scaling and full-panel rendering in [#27](https://github.com/j4v3l/ADS-B_TUI/pull/27).
- [@gsmitheidw](https://github.com/gsmitheidw) reported the Windows configuration issue in [#26](https://github.com/j4v3l/ADS-B_TUI/issues/26).
- [Ratatui](https://github.com/ratatui-org/ratatui) - Terminal UI framework
- [ADS-B Community](https://www.ads-b.com/) - For the amazing aviation data
- [Rust Community](https://www.rust-lang.org/) - For the excellent programming language

## 📞 Support

- **Issues**: [GitHub Issues](https://github.com/j4v3l/ADS-B_TUI/issues)
- **Discussions**: [GitHub Discussions](https://github.com/j4v3l/ADS-B_TUI/discussions)
- **Documentation**: [Wiki](https://github.com/j4v3l/ADS-B_TUI/wiki)

---

Happy flying! ✈️
