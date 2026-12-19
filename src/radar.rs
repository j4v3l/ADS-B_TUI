use std::cmp::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line as TextLine, Span};
use ratatui::widgets::canvas::{Canvas, Circle, Line as CanvasLine, Points};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph, Wrap};
use ratatui::Frame;

use crate::app::{App, LayoutMode, RadarBlip, RadarRenderer};
use crate::model::{seen_seconds, Aircraft};

const SWEEP_PERIOD_MS: u64 = 4500;
const MIN_RANGE_NM: f64 = 1.0;
const MIN_ASPECT: f64 = 0.2;
/// A terminal cell is this many times taller than it is wide (standard monospace font).
/// Braille dots are 2x4 per cell, which makes a single dot square at this ratio.
const CELL_ASPECT: f64 = 2.0;
const LABEL_MAX_LEN: usize = 6;

#[derive(Clone, Copy)]
pub struct RadarTheme {
    pub accent: Color,
    pub dim: Color,
    pub fav: Color,
    pub warn: Color,
    pub highlight: Color,
    pub panel_bg: Color,
}

#[derive(Clone, Copy)]
pub struct RadarSettings {
    pub range_nm: f64,
    /// Y/X scale factor. `0.0` (the default) means "auto": the aspect is derived
    /// from the panel size so that a circle always renders as a circle.
    pub aspect: f64,
    pub renderer: RadarRenderer,
    pub blip: RadarBlip,
}

/// Number of range rings drawn on the canvas.
const RING_COUNT: u32 = 4;

/// How data coordinates (nm offsets from the radar centre) map onto the panel.
///
/// `x_half` / `y_half` are the half-widths of the visible window in nm: the panel
/// shows `[-x_half, x_half]` on X and `[-y_half, y_half]` on Y, i.e. the whole
/// rectangle is used for data, corners included. They are chosen so that one nm
/// covers the same physical distance on both axes (isotropy) and so that the whole
/// range circle stays visible.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RadarGeometry {
    aspect: f64,
    x_half: f64,
    y_half: f64,
}

impl RadarGeometry {
    /// `inner_w` x `inner_h` is the drawable panel size in cells (borders excluded).
    fn resolve(configured_aspect: f64, range_nm: f64, inner_w: f64, inner_h: f64) -> Self {
        let range = range_nm.max(MIN_RANGE_NM);
        if configured_aspect > 0.0 {
            // Manual override: keep the historical behaviour (X pinned to +/-range).
            let aspect = configured_aspect.max(MIN_ASPECT);
            return Self {
                aspect,
                x_half: range,
                y_half: range * aspect,
            };
        }

        // Auto: cells are CELL_ASPECT times taller than wide, and one unit spans
        // inner_w cells horizontally versus inner_h cells vertically, so the
        // isotropic aspect is CELL_ASPECT * inner_h / inner_w.
        let aspect = if inner_w > 0.0 && inner_h > 0.0 {
            CELL_ASPECT * inner_h / inner_w
        } else {
            1.0
        };
        Self {
            aspect,
            x_half: (range / aspect).max(range),
            y_half: (range * aspect).max(range),
        }
    }

    /// Whether a point belongs to the visible window (the full rectangle).
    fn contains(&self, x: f64, y: f64) -> bool {
        x.abs() <= self.x_half && y.abs() <= self.y_half
    }

    /// Half-extent of the longer window axis: the outermost range ring touches
    /// the panel border there and is cropped by the window on the short axis.
    fn outer_radius(&self) -> f64 {
        self.x_half.max(self.y_half)
    }

    /// Radii of the range rings in nm. They are evenly spaced up to the long-axis
    /// border and stay perfect circles (one nm is identical on both axes); the
    /// window crops the ones that stick out on the short axis.
    fn ring_radii(&self) -> impl Iterator<Item = f64> {
        let outer = self.outer_radius();
        (1..=RING_COUNT).map(move |i| outer * f64::from(i) / f64::from(RING_COUNT))
    }

    /// Clips a segment starting at the centre to the window, so lines aimed
    /// beyond the short axis stop exactly at the border instead of overshooting.
    fn clip_to_window(&self, x: f64, y: f64) -> (f64, f64) {
        let tx = if x.abs() > f64::EPSILON {
            self.x_half / x.abs()
        } else {
            1.0
        };
        let ty = if y.abs() > f64::EPSILON {
            self.y_half / y.abs()
        } else {
            1.0
        };
        let t = 1.0_f64.min(tx).min(ty);
        (x * t, y * t)
    }
}

/// Drawable geometry for `area` (block borders excluded).
fn geometry_for(area: Rect, settings: RadarSettings) -> RadarGeometry {
    RadarGeometry::resolve(
        settings.aspect,
        settings.range_nm,
        area.width.saturating_sub(2) as f64,
        area.height.saturating_sub(2) as f64,
    )
}

/// Half-extents (nm) of the rectangular window the radar draws for `area`.
///
/// Exposed so the rest of the app (directional navigation) can offer exactly the
/// targets that are on screen.
pub fn window_half_extents(area: Rect, settings: RadarSettings) -> (f64, f64) {
    let geometry = geometry_for(area, settings);
    (geometry.x_half, geometry.y_half)
}

pub fn render(
    f: &mut Frame,
    area: Rect,
    app: &App,
    indices: &[usize],
    theme: RadarTheme,
    settings: RadarSettings,
) {
    let geometry = geometry_for(area, settings);
    let show_labels = app.radar_labels && matches!(app.layout_mode, LayoutMode::Radar);
    let data = match collect_data(app, indices, settings.range_nm, geometry, show_labels) {
        Some(data) => data,
        None => {
            render_empty(f, area, theme);
            return;
        }
    };

    let use_canvas = matches!(settings.renderer, RadarRenderer::Canvas);
    if use_canvas && area.width >= 8 && area.height >= 6 {
        render_canvas(f, area, &data, theme, settings);
    } else {
        render_ascii(f, area, &data, theme, settings);
    }

    if matches!(app.layout_mode, LayoutMode::Radar) {
        if let Some(selection) = &data.selection {
            render_selection_panel(f, area, theme, selection);
        }
    }
}

#[derive(Clone, Copy)]
struct RadarPoint {
    x: f64,
    y: f64,
    track: Option<f64>,
    fav: bool,
    current: bool,
    selected: bool,
    seen_secs: Option<f64>,
}

struct RadarLabel {
    x: f64,
    y: f64,
    text: String,
    id: String,
    dist: f64,
    fav: bool,
    fresh: bool,
    selected: bool,
}

struct RadarData {
    points: Vec<RadarPoint>,
    range_nm: f64,
    selection: Option<RadarSelection>,
    labels: Vec<RadarLabel>,
}

struct RadarSelection {
    position: Option<(f64, f64)>,
    lines: Vec<String>,
}

fn collect_data(
    app: &App,
    indices: &[usize],
    range_nm: f64,
    geometry: RadarGeometry,
    collect_labels: bool,
) -> Option<RadarData> {
    struct RawPoint {
        lat: f64,
        lon: f64,
        track: Option<f64>,
        fav: bool,
        current: bool,
        selected: bool,
        seen_secs: Option<f64>,
        label: Option<LabelInfo>,
    }

    let selected_idx = app
        .table_state
        .selected()
        .and_then(|row| indices.get(row))
        .copied();

    let mut sum_lat = 0.0;
    let mut sum_lon = 0.0;
    let mut current_points = 0usize;
    let mut raw_points: Vec<RawPoint> = Vec::new();

    for idx in indices {
        let ac = &app.data.aircraft[*idx];
        let selected = selected_idx == Some(*idx);
        if let (Some(lat), Some(lon)) = (ac.lat, ac.lon) {
            let label = if collect_labels { label_info(ac) } else { None };
            raw_points.push(RawPoint {
                lat,
                lon,
                track: ac.track,
                fav: app.is_favorite(ac),
                current: true,
                selected,
                seen_secs: seen_seconds(ac),
                label,
            });
            sum_lat += lat;
            sum_lon += lon;
            current_points += 1;
        }
        if let Some(trail) = app.trail_for(ac) {
            for point in trail {
                raw_points.push(RawPoint {
                    lat: point.lat,
                    lon: point.lon,
                    track: None,
                    fav: app.is_favorite(ac),
                    current: false,
                    selected: false,
                    seen_secs: None,
                    label: None,
                });
            }
        }
    }

    if raw_points.is_empty() || current_points == 0 {
        return None;
    }

    let (center_lat, center_lon) = app
        .radar_center()
        .map(|center| (center.lat, center.lon))
        .or_else(|| app.site().map(|site| (site.lat, site.lon)))
        .unwrap_or((
            sum_lat / current_points as f64,
            sum_lon / current_points as f64,
        ));

    let range_nm = range_nm.max(MIN_RANGE_NM);
    let mut points = Vec::with_capacity(raw_points.len());
    let mut labels = Vec::new();
    for raw in raw_points {
        let dist = distance_nm(center_lat, center_lon, raw.lat, raw.lon);
        let bearing = bearing_deg(center_lat, center_lon, raw.lat, raw.lon).to_radians();
        let x = dist * bearing.sin();
        let y = dist * bearing.cos();
        // The viewport is the whole rectangle, not just the range circle: targets
        // beyond `range_nm` are still plotted as long as they are on screen.
        if !geometry.contains(x, y) {
            continue;
        }
        points.push(RadarPoint {
            x,
            y,
            track: raw.track,
            fav: raw.fav,
            current: raw.current,
            selected: raw.selected,
            seen_secs: raw.seen_secs,
        });
        if collect_labels {
            if let Some(info) = raw.label {
                let fresh = raw.seen_secs.map(|s| s <= 1.0).unwrap_or(false);
                labels.push(RadarLabel {
                    x,
                    y,
                    text: info.text,
                    id: info.id,
                    dist,
                    fav: raw.fav,
                    fresh,
                    selected: raw.selected,
                });
            }
        }
    }

    let selection = selected_aircraft(app, indices, center_lat, center_lon, geometry);

    Some(RadarData {
        points,
        range_nm,
        selection,
        labels,
    })
}

fn render_empty(f: &mut Frame, area: Rect, theme: RadarTheme) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title("RADAR");
    let paragraph = Paragraph::new(vec![TextLine::from(Span::styled(
        "No position data",
        Style::default().fg(theme.dim),
    ))])
    .block(block)
    .wrap(Wrap { trim: true })
    .style(Style::default().bg(theme.panel_bg));
    f.render_widget(paragraph, area);
}

fn render_canvas(
    f: &mut Frame,
    area: Rect,
    data: &RadarData,
    theme: RadarTheme,
    settings: RadarSettings,
) {
    let range = data.range_nm.max(MIN_RANGE_NM);
    // The canvas draws on the area minus the block borders, so derive the
    // geometry from the drawable size rather than the outer rect.
    let geometry = geometry_for(area, settings);
    let x_bounds = [-geometry.x_half, geometry.x_half];
    let y_bounds = [-geometry.y_half, geometry.y_half];

    // The sweep reaches the outer ring and is clipped to the window, so it stops
    // on the border instead of running past the short axis.
    let sweep_rad = sweep_angle(SWEEP_PERIOD_MS);
    let (sweep_x, sweep_y) = geometry.clip_to_window(
        geometry.outer_radius() * sweep_rad.sin(),
        geometry.outer_radius() * sweep_rad.cos(),
    );

    let mut trail = Vec::new();
    let mut trail_fav = Vec::new();
    let mut current = Vec::new();
    let mut current_fresh = Vec::new();
    let mut current_fav = Vec::new();
    let mut current_selected = Vec::new();

    for point in &data.points {
        let coord = (point.x, point.y);
        if point.current {
            if point.selected {
                current_selected.push(coord);
            } else if point.fav {
                current_fav.push(coord);
            } else if point.seen_secs.map(|s| s <= 1.0).unwrap_or(false) {
                current_fresh.push(coord);
            } else {
                current.push(coord);
            }
        } else if point.fav {
            trail_fav.push(coord);
        } else {
            trail.push(coord);
        }
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title("RADAR");
    let canvas = Canvas::default()
        .block(block)
        .x_bounds(x_bounds)
        .y_bounds(y_bounds)
        .background_color(theme.panel_bg)
        .marker(Marker::Braille)
        .paint(|ctx| {
            // Rings are spaced out to the long-axis border: perfect circles that
            // the window crops on the short axis.
            for radius in geometry.ring_radii() {
                ctx.draw(&Circle {
                    x: 0.0,
                    y: 0.0,
                    radius,
                    color: theme.dim,
                });
            }
            ctx.draw(&CanvasLine {
                x1: -geometry.x_half,
                y1: 0.0,
                x2: geometry.x_half,
                y2: 0.0,
                color: theme.dim,
            });
            ctx.draw(&CanvasLine {
                x1: 0.0,
                y1: -geometry.y_half,
                x2: 0.0,
                y2: geometry.y_half,
                color: theme.dim,
            });
            ctx.draw(&CanvasLine {
                x1: 0.0,
                y1: 0.0,
                x2: sweep_x,
                y2: sweep_y,
                color: theme.warn,
            });
            if !trail.is_empty() {
                ctx.draw(&Points {
                    coords: &trail,
                    color: theme.dim,
                });
            }
            if !trail_fav.is_empty() {
                ctx.draw(&Points {
                    coords: &trail_fav,
                    color: theme.fav,
                });
            }

            match settings.blip {
                RadarBlip::Dot => {
                    if !current.is_empty() {
                        ctx.draw(&Points {
                            coords: &current,
                            color: theme.dim,
                        });
                    }
                    if !current_fresh.is_empty() {
                        ctx.draw(&Points {
                            coords: &current_fresh,
                            color: theme.accent,
                        });
                    }
                    if !current_fav.is_empty() {
                        ctx.draw(&Points {
                            coords: &current_fav,
                            color: theme.fav,
                        });
                    }
                    if !current_selected.is_empty() {
                        ctx.draw(&Points {
                            coords: &current_selected,
                            color: theme.highlight,
                        });
                    }
                }
                _ => {
                    for point in &data.points {
                        if !point.current || point.selected {
                            continue;
                        }
                        let color = if point.fav {
                            theme.fav
                        } else if point.seen_secs.map(|s| s <= 1.0).unwrap_or(false) {
                            theme.accent
                        } else {
                            theme.dim
                        };
                        let glyph = blip_glyph(settings.blip, point.track);
                        ctx.print(
                            point.x,
                            point.y,
                            TextLine::from(Span::styled(
                                glyph.to_string(),
                                Style::default().fg(color),
                            )),
                        );
                    }
                }
            }
            if !data.labels.is_empty() {
                let label_offset = (range * 0.02).clamp(0.6, 5.0);
                let mut selected_labels = Vec::new();
                let mut fav_labels = Vec::new();
                let mut other_labels = Vec::new();

                for label in &data.labels {
                    if label.selected {
                        selected_labels.push(label);
                    } else if label.fav {
                        fav_labels.push(label);
                    } else {
                        other_labels.push(label);
                    }
                }

                other_labels.sort_by(|a, b| a.dist.partial_cmp(&b.dist).unwrap_or(Ordering::Equal));

                let max_labels = label_capacity(area);
                let mut drawn = Vec::new();
                append_unique_labels(&mut drawn, &selected_labels);
                append_unique_labels(&mut drawn, &fav_labels);
                let remaining = max_labels.saturating_sub(drawn.len());
                if remaining > 0 {
                    append_unique_labels(
                        &mut drawn,
                        &other_labels[..remaining.min(other_labels.len())],
                    );
                }

                for label in drawn {
                    let color = if label.selected {
                        theme.highlight
                    } else if label.fav {
                        theme.fav
                    } else if label.fresh {
                        theme.accent
                    } else {
                        theme.dim
                    };
                    ctx.print(
                        label.x,
                        label.y + label_offset,
                        TextLine::from(Span::styled(
                            label.text.clone(),
                            Style::default().fg(color),
                        )),
                    );
                }
            }
            for point in &data.points {
                if !point.current || !point.selected {
                    continue;
                }
                let glyph = selected_blip_glyph(settings.blip, point.track);
                ctx.print(
                    point.x,
                    point.y,
                    TextLine::from(Span::styled(
                        glyph.to_string(),
                        Style::default()
                            .fg(theme.highlight)
                            .add_modifier(Modifier::BOLD),
                    )),
                );
            }
            if let Some(selection) = &data.selection {
                if let Some((x, y)) = selection.position {
                    let marker = (range * 0.025).clamp(0.75, 6.0);
                    ctx.draw(&Circle {
                        x,
                        y,
                        radius: marker,
                        color: theme.highlight,
                    });
                    ctx.draw(&CanvasLine {
                        x1: x - marker,
                        y1: y,
                        x2: x + marker,
                        y2: y,
                        color: theme.highlight,
                    });
                    ctx.draw(&CanvasLine {
                        x1: x,
                        y1: y - marker,
                        x2: x,
                        y2: y + marker,
                        color: theme.highlight,
                    });
                }
            }
        });
    f.render_widget(canvas, area);
}

fn render_ascii(
    f: &mut Frame,
    area: Rect,
    data: &RadarData,
    theme: RadarTheme,
    settings: RadarSettings,
) {
    let width = area.width.saturating_sub(2) as usize;
    let height = area.height.saturating_sub(2) as usize;
    if width == 0 || height == 0 {
        return;
    }

    let geometry = geometry_for(area, settings);
    let span_x = width.saturating_sub(1) as f64;
    let span_y = height.saturating_sub(1) as f64;

    let mut grid = vec![vec![('.', 0u8); width]; height];
    let cx = width / 2;
    let cy = height / 2;
    set_grid(&mut grid, cx, cy, '+', 1);

    let sweep_rad = sweep_angle(SWEEP_PERIOD_MS);
    let (sweep_x, sweep_y) = geometry.clip_to_window(
        geometry.outer_radius() * sweep_rad.sin(),
        geometry.outer_radius() * sweep_rad.cos(),
    );
    let end_dx = (sweep_x / geometry.x_half) * span_x * 0.5;
    let end_dy = (sweep_y / geometry.y_half) * span_y * 0.5;
    let steps = width.max(height).max(1);
    for step in 0..=steps {
        let t = step as f64 / steps as f64;
        let x = (cx as f64 + t * end_dx).round() as isize;
        let y = (cy as f64 - t * end_dy).round() as isize;
        let xi = x.clamp(0, width.saturating_sub(1) as isize) as usize;
        let yi = y.clamp(0, height.saturating_sub(1) as isize) as usize;
        set_grid(&mut grid, xi, yi, ':', 0);
    }

    for point in &data.points {
        let x = ((point.x / geometry.x_half + 1.0) * 0.5 * span_x) as isize;
        let y = ((1.0 - (point.y / geometry.y_half + 1.0) * 0.5) * span_y) as isize;
        let xi = x.clamp(0, width.saturating_sub(1) as isize) as usize;
        let yi = y.clamp(0, height.saturating_sub(1) as isize) as usize;
        let (ch, prio) = ascii_point_marker(point);
        set_grid(&mut grid, xi, yi, ch, prio);
    }

    if let Some(selection) = &data.selection {
        if let Some((x, y)) = selection.position {
            let sx = ((x / geometry.x_half + 1.0) * 0.5 * span_x) as isize;
            let sy = ((1.0 - (y / geometry.y_half + 1.0) * 0.5) * span_y) as isize;
            let xi = sx.clamp(0, width.saturating_sub(1) as isize) as usize;
            let yi = sy.clamp(0, height.saturating_sub(1) as isize) as usize;
            set_grid(&mut grid, xi, yi, 'X', 5);
        }
    }

    let mut lines = Vec::with_capacity(height);
    for row in grid {
        let line: String = row.into_iter().map(|(ch, _)| ch).collect();
        lines.push(TextLine::from(Span::styled(
            line,
            Style::default().fg(theme.dim),
        )));
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title("RADAR");
    let paragraph = Paragraph::new(lines)
        .block(block)
        .style(Style::default().bg(theme.panel_bg));
    f.render_widget(paragraph, area);
}

fn render_selection_panel(
    f: &mut Frame,
    area: Rect,
    theme: RadarTheme,
    selection: &RadarSelection,
) {
    if selection.lines.is_empty() || area.width < 12 || area.height < 6 {
        return;
    }
    let mut height = selection.lines.len() as u16 + 2;
    height = height.min(area.height.saturating_sub(2)).max(6);
    let mut width = 34u16.min(area.width.saturating_sub(2));
    if width < 12 {
        width = area.width.saturating_sub(2).max(12);
    }
    let x = area.x.saturating_add(1);
    let y = area
        .y
        .saturating_add(area.height.saturating_sub(height + 1));
    let panel = Rect {
        x,
        y,
        width,
        height,
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title("TARGET");
    let mut styled_lines = Vec::new();
    for (i, line) in selection.lines.iter().enumerate() {
        let styled = if i == 0 {
            TextLine::from(Span::styled(
                line.clone(),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ))
        } else {
            TextLine::from(Span::raw(line.clone()))
        };
        styled_lines.push(styled);
    }
    let paragraph = Paragraph::new(styled_lines)
        .block(block)
        .style(Style::default().bg(theme.panel_bg))
        .wrap(Wrap { trim: true });
    f.render_widget(paragraph, panel);
}

fn label_capacity(area: Rect) -> usize {
    let width = area.width.saturating_sub(2) as usize;
    let height = area.height.saturating_sub(2) as usize;
    let by_width = (width / 10).max(2);
    let by_height = (height / 3).max(2);
    by_width.min(by_height).clamp(2, 12)
}

fn append_unique_labels<'a>(target: &mut Vec<&'a RadarLabel>, source: &[&'a RadarLabel]) {
    for label in source {
        if !target.iter().any(|existing| existing.id == label.id) {
            target.push(*label);
        }
    }
}

fn blip_glyph(style: RadarBlip, track: Option<f64>) -> &'static str {
    match style {
        RadarBlip::Plane => track.map(direction_glyph).unwrap_or("✈"),
        RadarBlip::Block => "■",
        RadarBlip::Dot => "•",
    }
}

fn selected_blip_glyph(style: RadarBlip, track: Option<f64>) -> &'static str {
    match style {
        RadarBlip::Dot => "◆",
        _ => blip_glyph(style, track),
    }
}

fn ascii_point_marker(point: &RadarPoint) -> (char, u8) {
    if point.selected {
        return ('X', 5);
    }
    match (point.fav, point.current) {
        (true, true) => ('F', 4),
        (false, true) => ('*', 3),
        (true, false) => ('f', 2),
        (false, false) => ('o', 1),
    }
}

fn direction_glyph(track: f64) -> &'static str {
    let mut heading = track % 360.0;
    if heading < 0.0 {
        heading += 360.0;
    }
    let idx = ((heading + 22.5) / 45.0).floor() as usize % 8;
    match idx {
        0 => "↑",
        1 => "↗",
        2 => "→",
        3 => "↘",
        4 => "↓",
        5 => "↙",
        6 => "←",
        _ => "↖",
    }
}

fn set_grid(grid: &mut [Vec<(char, u8)>], x: usize, y: usize, ch: char, prio: u8) {
    if let Some(row) = grid.get_mut(y) {
        if let Some(cell) = row.get_mut(x) {
            if prio >= cell.1 {
                *cell = (ch, prio);
            }
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn sweep_angle(period_ms: u64) -> f64 {
    if period_ms == 0 {
        return 0.0;
    }
    let sweep_pos = (now_ms() % period_ms) as f64 / period_ms as f64;
    sweep_pos * std::f64::consts::TAU
}

pub(crate) fn distance_nm(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let dlat = (lat2 - lat1).to_radians();
    let dlon = (lon2 - lon1).to_radians();
    let lat1 = lat1.to_radians();
    let lat2 = lat2.to_radians();
    let a = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * a.sqrt().asin() * 3440.065
}

pub(crate) fn bearing_deg(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let lat1 = lat1.to_radians();
    let lat2 = lat2.to_radians();
    let dlon = (lon2 - lon1).to_radians();
    let y = dlon.sin() * lat2.cos();
    let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlon.cos();
    let mut deg = y.atan2(x).to_degrees();
    if deg < 0.0 {
        deg += 360.0;
    }
    deg
}

struct LabelInfo {
    id: String,
    text: String,
}

fn label_info(ac: &Aircraft) -> Option<LabelInfo> {
    let callsign = ac
        .flight
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    if let Some(value) = callsign {
        let clean = value.to_ascii_uppercase();
        return Some(LabelInfo {
            id: clean.clone(),
            text: truncate_text(&clean, LABEL_MAX_LEN),
        });
    }
    let hex = ac.hex.as_deref().map(str::trim).filter(|v| !v.is_empty())?;
    let id = hex.to_ascii_lowercase();
    let text = truncate_text(&id.to_ascii_uppercase(), LABEL_MAX_LEN);
    Some(LabelInfo { id, text })
}

fn truncate_text(value: &str, max_len: usize) -> String {
    if max_len == 0 {
        return value.to_string();
    }
    value.chars().take(max_len).collect()
}

fn selected_aircraft(
    app: &App,
    indices: &[usize],
    center_lat: f64,
    center_lon: f64,
    geometry: RadarGeometry,
) -> Option<RadarSelection> {
    let idx = app
        .table_state
        .selected()
        .and_then(|row| indices.get(row).copied())?;
    let ac = &app.data.aircraft[idx];
    let callsign = ac
        .flight
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("--");
    let hex = ac.hex.as_deref().unwrap_or("--");
    let mut lines = Vec::new();
    lines.push(callsign.to_string());
    lines.push(format!("HEX      {hex}"));

    let mut position = None;
    if let (Some(lat), Some(lon)) = (ac.lat, ac.lon) {
        let dist = distance_nm(center_lat, center_lon, lat, lon);
        let brg = bearing_deg(center_lat, center_lon, lat, lon);
        let dist_text = format!("{dist:.1} nm");
        let brg_text = format!("{brg:.0}°");
        lines.push(format!("RNG/BRG  {dist_text} / {brg_text}"));
        let bearing = brg.to_radians();
        let x = dist * bearing.sin();
        let y = dist * bearing.cos();
        if geometry.contains(x, y) {
            position = Some((x, y));
        } else {
            lines.push("RADAR    OUT OF RANGE".to_string());
        }
    } else {
        lines.push("RNG/BRG  -- / --".to_string());
        lines.push("RADAR    NO POSITION".to_string());
    }

    let alt = ac.alt_baro.or(ac.alt_geom);
    let alt_text = alt
        .map(|v| format!("{v} ft"))
        .unwrap_or_else(|| "--".to_string());
    let gs_text = ac
        .gs
        .map(|v| format!("{v:.0} kt"))
        .unwrap_or_else(|| "--".to_string());
    let trk_text = ac
        .track
        .map(|v| format!("{v:.0}°"))
        .unwrap_or_else(|| "--".to_string());
    let seen_text = seen_seconds(ac)
        .map(|v| format!("{v:.1}s"))
        .unwrap_or_else(|| "--".to_string());

    lines.push(format!("ALT/GS  {alt_text} / {gs_text}"));
    lines.push(format!("TRK/SE  {trk_text} / {seen_text}"));

    Some(RadarSelection { position, lines })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Aircraft;
    use std::collections::HashSet;
    use std::path::PathBuf;
    use std::time::Duration;

    fn make_app() -> App {
        App::new(
            "http://example".to_string(),
            Vec::new(),
            Duration::from_secs(1),
            60.0,
            false,
            5,
            8,
            HashSet::new(),
            String::new(),
            LayoutMode::Radar,
            crate::app::ThemeMode::Default,
            true,
            true,
            true,
            Duration::from_millis(400),
            PathBuf::from("adsb-tui.toml"),
            3,
            None,
            None,
            false,
            50.0,
            1.0,
            RadarRenderer::Canvas,
            false,
            RadarBlip::Dot,
            false,
            false,
            Duration::from_secs(1),
            Duration::from_secs(1),
            1,
            10,
            true,
            true,
            Duration::from_millis(300),
            0.2,
            10.0,
            0.5,
            Duration::from_secs(60),
            true,
            true,
            true,
            crate::app::FlagStyle::Emoji,
            "msg_rate_total".to_string(),
            "kbps_total".to_string(),
            "msg_rate_avg".to_string(),
            true,
            Some(PathBuf::from("adsb-watchlist.toml")),
            Vec::new(),
        )
    }

    fn positioned_aircraft(hex: &str, lat: f64, lon: f64) -> Aircraft {
        Aircraft {
            hex: Some(hex.to_string()),
            lat: Some(lat),
            lon: Some(lon),
            ..Aircraft::default()
        }
    }

    #[test]
    fn direction_glyph_maps_cardinals() {
        assert_eq!(direction_glyph(0.0), "↑");
        assert_eq!(direction_glyph(45.0), "↗");
        assert_eq!(direction_glyph(90.0), "→");
        assert_eq!(direction_glyph(135.0), "↘");
        assert_eq!(direction_glyph(180.0), "↓");
        assert_eq!(direction_glyph(225.0), "↙");
        assert_eq!(direction_glyph(270.0), "←");
        assert_eq!(direction_glyph(315.0), "↖");
        assert_eq!(direction_glyph(360.0), "↑");
    }

    #[test]
    fn label_info_prefers_callsign() {
        let ac = Aircraft {
            flight: Some("aal123".to_string()),
            hex: Some("ab12cd".to_string()),
            ..Default::default()
        };
        let info = label_info(&ac).expect("label info");
        assert_eq!(info.id, "AAL123");
        assert_eq!(info.text, "AAL123");
    }

    #[test]
    fn label_info_falls_back_to_hex() {
        let ac = Aircraft {
            flight: None,
            hex: Some("ab12cd".to_string()),
            ..Default::default()
        };
        let info = label_info(&ac).expect("label info");
        assert_eq!(info.id, "ab12cd");
        assert_eq!(info.text, "AB12CD");
    }

    #[test]
    fn label_info_truncates() {
        let ac = Aircraft {
            flight: Some("LONGCALLSIGN".to_string()),
            hex: None,
            ..Default::default()
        };
        let info = label_info(&ac).expect("label info");
        assert_eq!(info.text.len(), LABEL_MAX_LEN);
        assert_eq!(info.text, "LONGCA");
    }

    #[test]
    fn blip_glyph_plane_uses_heading() {
        assert_eq!(blip_glyph(RadarBlip::Plane, Some(90.0)), "→");
        assert_eq!(blip_glyph(RadarBlip::Plane, None), "✈");
    }

    #[test]
    fn selected_current_aircraft_is_marked_without_labels() {
        let mut app = make_app();
        app.radar_center = Some(crate::app::RadarCenter { lat: 0.0, lon: 0.0 });
        app.data.aircraft = vec![
            positioned_aircraft("north", 0.1, 0.0),
            positioned_aircraft("east", 0.0, 0.1),
        ];
        app.table_state.select(Some(1));
        let indices = vec![0, 1];

        let geometry = RadarGeometry::resolve(app.radar_aspect, 50.0, 60.0, 20.0);
        let data = collect_data(&app, &indices, 50.0, geometry, false).expect("radar data");
        let selected: Vec<_> = data.points.iter().filter(|point| point.selected).collect();

        assert_eq!(selected.len(), 1);
        assert!(selected[0].current);
        assert!(selected[0].x > 0.0);
        assert!(data.labels.is_empty());
    }

    #[test]
    fn out_of_range_selection_has_panel_status_without_plotted_point() {
        let mut app = make_app();
        app.radar_center = Some(crate::app::RadarCenter { lat: 0.0, lon: 0.0 });
        app.data.aircraft = vec![positioned_aircraft("far", 1.0, 0.0)];
        app.table_state.select(Some(0));
        let indices = vec![0];

        let geometry = RadarGeometry::resolve(app.radar_aspect, 5.0, 60.0, 20.0);
        let data = collect_data(&app, &indices, 5.0, geometry, true).expect("radar data");
        let selection = data.selection.expect("selected aircraft");

        assert!(selection.position.is_none());
        assert!(selection
            .lines
            .iter()
            .any(|line| line == "RADAR    OUT OF RANGE"));
        assert!(data.points.iter().all(|point| !point.selected));
    }

    #[test]
    fn collect_data_uses_the_whole_window_not_just_the_range_circle() {
        let mut app = make_app();
        app.radar_center = Some(crate::app::RadarCenter { lat: 0.0, lon: 0.0 });
        app.data.aircraft = vec![
            positioned_aircraft("inside", 0.4, 0.0), // 24 nm north, inside the circle
            positioned_aircraft("corner", 0.7, 0.7), // 59 nm diagonal, beyond range but on screen
            positioned_aircraft("beyond", 1.0, 0.0), // 60 nm north, off the short axis
        ];
        let indices = vec![0, 1, 2];

        // Wide panel: 60x20 cells => aspect 2/3 => X stretches to range/aspect,
        // Y stays at range, and one nm is identical on both axes.
        let geometry = RadarGeometry::resolve(0.0, 50.0, 60.0, 20.0);
        assert!((geometry.x_half - 75.0).abs() < 1e-9);
        assert_eq!(geometry.y_half, 50.0);

        let data = collect_data(&app, &indices, 50.0, geometry, false).expect("radar data");
        let plotted: Vec<&RadarPoint> = data.points.iter().filter(|point| point.current).collect();

        assert_eq!(plotted.len(), 2, "expected the inside and corner targets");
        assert!(
            plotted.iter().any(|point| point.x > 30.0 && point.y > 30.0),
            "the target beyond the range circle must still be plotted"
        );
        assert!(
            plotted.iter().all(|point| point.y <= geometry.y_half),
            "nothing outside the window may be plotted"
        );
    }

    #[test]
    fn ascii_marker_prioritizes_selected_aircraft() {
        let point = RadarPoint {
            x: 0.0,
            y: 0.0,
            track: None,
            fav: false,
            current: true,
            selected: true,
            seen_secs: None,
        };

        assert_eq!(ascii_point_marker(&point), ('X', 5));
    }

    #[test]
    fn auto_geometry_derives_aspect_from_panel_size() {
        // Wide panel: Y is the binding axis, X shows extra room around the circle.
        let wide = RadarGeometry::resolve(0.0, 200.0, 100.0, 20.0);
        assert!((wide.aspect - 0.4).abs() < 1e-9);
        assert!((wide.y_half - 200.0).abs() < 1e-9);
        assert!((wide.x_half - 500.0).abs() < 1e-6);

        // Tall panel: X is the binding axis.
        let tall = RadarGeometry::resolve(0.0, 200.0, 20.0, 100.0);
        assert!((tall.aspect - 10.0).abs() < 1e-9);
        assert!((tall.x_half - 200.0).abs() < 1e-9);
        assert!((tall.y_half - 2000.0).abs() < 1e-6);

        // Balanced panel: one nm is one cell-pair on both axes.
        let balanced = RadarGeometry::resolve(0.0, 200.0, 40.0, 20.0);
        assert!((balanced.aspect - 1.0).abs() < 1e-9);
        assert!((balanced.x_half - 200.0).abs() < 1e-9);
        assert!((balanced.y_half - 200.0).abs() < 1e-9);
    }

    #[test]
    fn auto_geometry_is_isotropic_and_keeps_the_range_circle_visible() {
        for (inner_w, inner_h) in [
            (100.0, 20.0),
            (40.0, 20.0),
            (20.0, 100.0),
            (80.0, 45.0),
            (7.0, 5.0),
            (600.0, 12.0),
            // Absurdly wide panel: the derived aspect is below any sane floor,
            // and circles must stay round there too.
            (1000.0, 4.0),
        ] {
            let range = 200.0;
            let geo = RadarGeometry::resolve(0.0, range, inner_w, inner_h);

            assert!(
                geo.x_half >= range && geo.y_half >= range,
                "range circle clipped for {inner_w}x{inner_h}: {geo:?}"
            );
            // One nm must cover the same physical distance on both axes:
            // cells are CELL_ASPECT taller than wide.
            let horizontal = geo.x_half / inner_w;
            let vertical = geo.y_half / (CELL_ASPECT * inner_h);
            assert!(
                (horizontal - vertical).abs() <= 1e-9 * horizontal.max(vertical),
                "not isotropic for {inner_w}x{inner_h}: {geo:?}"
            );
        }
    }

    #[test]
    fn manual_aspect_keeps_x_at_range_and_scales_y() {
        let geo = RadarGeometry::resolve(1.5, 100.0, 100.0, 30.0);
        assert_eq!(geo.aspect, 1.5);
        assert_eq!(geo.x_half, 100.0);
        assert_eq!(geo.y_half, 150.0);
    }

    #[test]
    fn manual_aspect_below_the_minimum_is_clamped() {
        let geo = RadarGeometry::resolve(0.05, 100.0, 100.0, 30.0);
        assert_eq!(geo.aspect, MIN_ASPECT);
        assert_eq!(geo.y_half, 100.0 * MIN_ASPECT);
    }

    /// Decodes the braille dots painted with `color` into (column, row) dot
    /// coordinates. One cell holds 2 dots horizontally and 4 vertically.
    fn painted_dots(buffer: &ratatui::buffer::Buffer, color: Color) -> Vec<(usize, usize)> {
        let mut dots = Vec::new();
        let width = buffer.area.width as usize;
        for (index, cell) in buffer.content().iter().enumerate() {
            if cell.fg != color {
                continue;
            }
            let Some(bits) = cell
                .symbol()
                .chars()
                .next()
                .and_then(|ch| (ch as u32).checked_sub(0x2800))
                .filter(|bits| *bits <= 0xFF)
            else {
                continue;
            };
            let col = index % width;
            let row = index / width;
            // Braille dot bit layout: 0-2 left column top to bottom,
            // 3-5 right column top to bottom, 6-7 bottom row.
            const OFFSETS: [(usize, usize); 8] = [
                (0, 0),
                (0, 1),
                (0, 2),
                (1, 0),
                (1, 1),
                (1, 2),
                (0, 3),
                (1, 3),
            ];
            for (bit, (dx, dy)) in OFFSETS.iter().enumerate() {
                if bits & (1 << bit) != 0 {
                    dots.push((col * 2 + dx, row * 4 + dy));
                }
            }
        }
        dots
    }

    #[test]
    fn canvas_uses_the_whole_window_and_draws_round_rings() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;

        // 62x22 outer => 60x20 drawable cells => 120x80 braille dots. With the old
        // fixed aspect of 1.0 this panel squashed everything vertically; the auto
        // aspect must keep one nm identical on both axes.
        let width = 62u16;
        let height = 22u16;
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");

        let mut app = make_app();
        app.radar_center = Some(crate::app::RadarCenter { lat: 0.0, lon: 0.0 });
        app.radar_labels = false;
        app.radar_aspect = 0.0; // auto
        app.table_state.select(None); // no TARGET panel overlaying the rings
                                      // A single target parked on the centre keeps blips out of the ring check.
        app.data.aircraft = vec![positioned_aircraft("centre", 0.0, 0.0)];
        let indices = vec![0];

        let dim = Color::Gray;
        let theme = RadarTheme {
            accent: Color::Cyan,
            dim,
            fav: Color::Yellow,
            warn: Color::Red,
            highlight: Color::White,
            panel_bg: Color::Black,
        };
        let settings = RadarSettings {
            range_nm: app.radar_range_nm,
            aspect: app.radar_aspect,
            renderer: RadarRenderer::Canvas,
            blip: RadarBlip::Dot,
        };
        let area = ratatui::layout::Rect::new(0, 0, width, height);

        terminal
            .draw(|frame| render(frame, area, &app, &indices, theme, settings))
            .expect("draw");

        let inner_w = width.saturating_sub(2) as usize;
        let inner_h = height.saturating_sub(2) as usize;
        let dots_w = inner_w * 2;
        let dots_h = inner_h * 4;
        let cx = dots_w / 2;
        let cy = dots_h / 2;
        let geometry = RadarGeometry::resolve(
            app.radar_aspect,
            app.radar_range_nm,
            inner_w as f64,
            inner_h as f64,
        );

        let buffer = terminal.backend().buffer();
        let painted = painted_dots(buffer, dim);
        assert!(
            !painted.is_empty(),
            "expected the range rings/crosshair to be drawn"
        );
        // The block border is one cell: two dots wide and four dots tall, so shift
        // the painted dots into panel-local coordinates before measuring them.
        let dots: Vec<(usize, usize)> = painted
            .iter()
            .map(|(x, y)| (x.saturating_sub(2), y.saturating_sub(4)))
            .collect();

        let min_x = dots.iter().map(|(x, _)| *x).min().expect("min x");
        let max_x = dots.iter().map(|(x, _)| *x).max().expect("max x");
        let min_y = dots.iter().map(|(_, y)| *y).min().expect("min y");
        let max_y = dots.iter().map(|(_, y)| *y).max().expect("max y");

        // The whole rectangle is used: the painted extent reaches all four borders
        // instead of stopping at the range circle inscribed in the panel.
        assert_eq!(
            (min_x, max_x, min_y, max_y),
            (0, dots_w - 1, 0, dots_h - 1),
            "the radar does not paint the full {dots_w}x{dots_h} dot window"
        );

        // The outer ring touches the long-axis borders (away from the crosshair),
        // and is cropped by the window on the short axis.
        assert!(
            dots.iter().any(|(x, y)| *x == dots_w - 1 && *y != cy),
            "the outer ring does not reach the right border"
        );
        assert!(
            dots.iter().any(|(x, y)| *x == 0 && *y != cy),
            "the outer ring does not reach the left border"
        );

        // Every ring that fits inside the window must be a perfect circle: one nm
        // covers the same number of dots on both axes. Rings are isolated by their
        // radius so the crosshair (same colour) cannot distort the measurement.
        let centre_x = (dots_w - 1) as f64 / 2.0;
        let centre_y = (dots_h - 1) as f64 / 2.0;
        let dots_per_nm = (dots_w - 1) as f64 / (2.0 * geometry.x_half);
        let short_half = geometry.x_half.min(geometry.y_half);
        let mut measured = 0usize;
        for radius_nm in geometry.ring_radii() {
            if radius_nm > short_half {
                continue; // cropped on the short axis: no bbox to measure
            }
            let expected = radius_nm * dots_per_nm;
            let ring: Vec<(usize, usize)> = dots
                .iter()
                .copied()
                .filter(|(x, y)| *x != cx && *y != cy) // crosshair + centre blip
                .filter(|(x, y)| {
                    let dx = *x as f64 - centre_x;
                    let dy = *y as f64 - centre_y;
                    ((dx * dx + dy * dy).sqrt() - expected).abs() <= 2.0
                })
                .collect();
            assert!(
                ring.len() >= 24,
                "ring at {radius_nm} nm (expected {expected:.1} dots) is barely painted: {} dots",
                ring.len()
            );
            let ring_w = ring.iter().map(|(x, _)| *x).max().unwrap()
                - ring.iter().map(|(x, _)| *x).min().unwrap();
            let ring_h = ring.iter().map(|(_, y)| *y).max().unwrap()
                - ring.iter().map(|(_, y)| *y).min().unwrap();
            assert!(
                (ring_w as i64 - ring_h as i64).abs() <= 3,
                "ring at {radius_nm} nm is not round: {ring_w}x{ring_h} dots \
                 (expected about {expected:.1} dots of radius)"
            );
            measured += 1;
        }
        assert!(
            measured >= 2,
            "expected at least two fully visible rings, measured {measured}"
        );
    }
}
