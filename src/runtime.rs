use anyhow::Result;
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io::{self, Stdout};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, SystemTime};

use crate::app::{App, InputMode, LayoutMode, RadarDirection};
use crate::export;
use crate::lookup::{LookupMessage, LookupRequest};
use crate::model::ApiResponse;
use crate::routes::{RouteMessage, RouteRequest};
use crate::storage;
use crate::ui;
use tracing::{debug, error, info};

pub fn init_terminal() -> Result<Terminal<CrosstermBackend<Stdout>>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;
    Ok(terminal)
}

pub fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> Result<()> {
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;
    Ok(())
}

pub fn run_app(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    mut app: App,
    rx: Receiver<Result<ApiResponse, String>>,
    routes: Option<RouteChannels>,
    lookup: Option<LookupChannels>,
    feed_updates: Option<Sender<Vec<String>>>,
) -> Result<()> {
    let tick_rate = Duration::from_millis(50);
    #[cfg(windows)]
    let mut keyboard = WindowsTextInput::default();
    info!("runtime loop started");
    let mut last_draw: Option<SystemTime> = None;
    loop {
        let mut dirty = false;
        while let Ok(message) = rx.try_recv() {
            match message {
                Ok(data) => {
                    debug!("data update received");
                    app.apply_update(data);
                }
                Err(err) => {
                    error!("data error: {err}");
                    app.apply_error(err);
                }
            }
            dirty = true;
        }

        if let Some(routes) = &routes {
            while let Ok(message) = routes.res_rx.try_recv() {
                match message {
                    RouteMessage::Results(results) => {
                        debug!("route results received: {}", results.len());
                        app.apply_routes(results);
                    }
                    RouteMessage::Error(err) => {
                        error!("route error: {err}");
                        app.set_route_error(err);
                    }
                }
                dirty = true;
            }
        }

        if let Some(lookup) = &lookup {
            while let Ok(message) = lookup.res_rx.try_recv() {
                match message {
                    LookupMessage::Result(data) => app.apply_lookup_result(data),
                    LookupMessage::Error(err) => app.apply_lookup_error(err),
                }
                dirty = true;
            }
        }

        let now = SystemTime::now();
        app.maybe_swap_snapshot(now);

        let draw_due = is_draw_due(now, last_draw, app.ui_interval);
        let poll_timeout = if dirty || draw_due {
            Duration::from_millis(0)
        } else {
            tick_rate
        };

        let mut indices = app.visible_indices();
        if event::poll(poll_timeout)? {
            match event::read()? {
                Event::Key(key) => {
                    #[cfg(windows)]
                    let key = keyboard.normalize(&app, key, std::time::Instant::now());
                    if handle_key(&mut app, key, &indices, &feed_updates, lookup.as_ref()) {
                        return Ok(());
                    }
                }
                Event::Mouse(mouse) => {
                    handle_mouse(&mut app, &indices, mouse);
                }
                #[cfg(windows)]
                Event::FocusLost => keyboard = WindowsTextInput::default(),
                _ => {}
            }
            dirty = true;
        }

        if dirty {
            indices = app.visible_indices();
        }
        app.restore_selection_by_key(&indices);
        app.clamp_selection_to(indices.len());
        app.update_selection_key(&indices);

        if let Some(routes) = &routes {
            let now = SystemTime::now();
            if app.route_enabled() && app.route_refresh_due(now) {
                if app.route_tar1090() {
                    let _ = routes.req_tx.send(Vec::new());
                    app.mark_route_poll(now);
                } else {
                    let requests = app.collect_route_requests(&indices, now);
                    if !requests.is_empty() {
                        let _ = routes.req_tx.send(requests);
                        app.mark_route_poll(now);
                    }
                }
            }
        }

        let now = SystemTime::now();
        let draw_due = is_draw_due(now, last_draw, app.ui_interval);
        if dirty || draw_due {
            terminal.draw(|f| ui::ui(f, &mut app, &indices))?;
            app.advance_tick();
            last_draw = Some(now);
        }
    }
}

fn editing_text(app: &App) -> bool {
    matches!(app.input_mode, InputMode::Filter | InputMode::Lookup)
        || (app.input_mode == InputMode::Config && app.config_editing)
}

// Crossterm exposes a completed Windows Alt+numpad character as a release
// without the virtual key code. Pair ordinary releases across mode changes.
#[cfg(any(windows, test))]
#[derive(Default)]
pub(crate) struct WindowsTextInput {
    down: std::collections::HashSet<char>,
    last_key_up: Option<(char, std::time::Instant)>,
}

#[cfg(any(windows, test))]
impl WindowsTextInput {
    pub(crate) fn normalize(
        &mut self,
        app: &App,
        key: KeyEvent,
        now: std::time::Instant,
    ) -> KeyEvent {
        let KeyCode::Char(ch) = key.code else {
            self.last_key_up = None;
            return key;
        };
        let id = ch.to_ascii_lowercase();
        // Alt+numpad keystrokes are hidden by Crossterm. Only suppress an
        // immediate duplicate, so a later Alt code can repeat the same letter.
        let duplicate = self.last_key_up.is_some_and(|(previous, time)| {
            previous == id && now.saturating_duration_since(time) < Duration::from_millis(30)
        });
        match key.kind {
            KeyEventKind::Press | KeyEventKind::Repeat => {
                self.last_key_up = None;
                self.down.insert(id);
            }
            KeyEventKind::Release if self.down.remove(&id) => self.last_key_up = Some((id, now)),
            // Releasing Shift before punctuation can change the reported character.
            KeyEventKind::Release if self.down.len() == 1 => {
                self.down.clear();
                self.last_key_up = Some((id, now));
            }
            KeyEventKind::Release
                if self.down.is_empty()
                    && !duplicate
                    && editing_text(app)
                    && !ch.is_control()
                    && !key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                self.last_key_up = None;
                return KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE);
            }
            KeyEventKind::Release => {}
        }
        key
    }
}

/// Returns true when the user confirms quitting.
pub(crate) fn handle_key(
    app: &mut App,
    key: KeyEvent,
    indices: &[usize],
    feed_updates: &Option<Sender<Vec<String>>>,
    lookup: Option<&LookupChannels>,
) -> bool {
    // Windows delivers a second event on key-up, possibly in a different input mode.
    match key.kind {
        KeyEventKind::Release => return false,
        KeyEventKind::Repeat => {
            let repeatable = match key.code {
                KeyCode::Up
                | KeyCode::Down
                | KeyCode::Left
                | KeyCode::Right
                | KeyCode::PageUp
                | KeyCode::PageDown
                | KeyCode::Backspace => true,
                KeyCode::Char(_) => {
                    editing_text(app) && !key.modifiers.contains(KeyModifiers::CONTROL)
                }
                _ => false,
            };
            if !repeatable {
                return false;
            }
        }
        KeyEventKind::Press => {}
    }
    match app.input_mode {
        InputMode::Normal => match key.code {
            KeyCode::Char('q') => app.open_quit_confirm(),
            KeyCode::Up if key.modifiers.contains(KeyModifiers::SHIFT) => {
                send_feed_update(feed_updates, app.pan_radar(RadarDirection::North));
            }
            KeyCode::Down if key.modifiers.contains(KeyModifiers::SHIFT) => {
                send_feed_update(feed_updates, app.pan_radar(RadarDirection::South));
            }
            KeyCode::Left if key.modifiers.contains(KeyModifiers::SHIFT) => {
                send_feed_update(feed_updates, app.pan_radar(RadarDirection::West));
            }
            KeyCode::Right if key.modifiers.contains(KeyModifiers::SHIFT) => {
                send_feed_update(feed_updates, app.pan_radar(RadarDirection::East));
            }
            KeyCode::Up if app.layout_mode == LayoutMode::Radar => {
                app.select_radar_direction(indices, RadarDirection::North);
            }
            KeyCode::Down if app.layout_mode == LayoutMode::Radar => {
                app.select_radar_direction(indices, RadarDirection::South);
            }
            KeyCode::Left if app.layout_mode == LayoutMode::Radar => {
                app.select_radar_direction(indices, RadarDirection::West);
            }
            KeyCode::Right if app.layout_mode == LayoutMode::Radar => {
                app.select_radar_direction(indices, RadarDirection::East);
            }
            KeyCode::Down => {
                app.next_row(indices.len());
                app.update_selection_key(indices);
            }
            KeyCode::Up => {
                app.previous_row(indices.len());
                app.update_selection_key(indices);
            }
            KeyCode::Char('s') => app.toggle_sort(),
            KeyCode::Char('/') => app.start_filter(),
            KeyCode::Char('c') => app.clear_filter(),
            KeyCode::Char('f') => toggle_favorite(app, indices),
            KeyCode::Char('t') => app.toggle_theme(),
            KeyCode::Char('l') => app.toggle_layout(),
            KeyCode::Char('R') | KeyCode::Char('r') => {
                app.set_layout(LayoutMode::Radar);
            }
            KeyCode::Char('P') | KeyCode::Char('p') => {
                app.set_layout(LayoutMode::Performance);
            }
            KeyCode::Char('b') | KeyCode::Char('B') => {
                app.toggle_radar_labels();
            }
            KeyCode::Char('+') | KeyCode::Char('=') => {
                send_feed_update(feed_updates, app.zoom_radar(0.8));
            }
            KeyCode::Char('-') => {
                send_feed_update(feed_updates, app.zoom_radar(1.25));
            }
            KeyCode::Char('m') => app.open_columns(),
            KeyCode::Char('C') => app.open_config(),
            KeyCode::Char('a') => {
                app.add_watchlist_from_selected(indices);
            }
            KeyCode::Char('g') | KeyCode::Char('G') => app.open_lookup(),
            KeyCode::Char('W') | KeyCode::Char('w') => app.open_watchlist(),
            KeyCode::Char('?') | KeyCode::Char('h') => app.open_help(),
            KeyCode::Char('e') => match export::export_csv(app, indices) {
                Ok(path) => {
                    info!("export csv {}", path);
                    app.set_last_export(path);
                }
                Err(err) => error!("export csv failed: {err}"),
            },
            KeyCode::Char('E') => match export::export_json(app) {
                Ok(path) => {
                    info!("export json {}", path);
                    app.set_last_export(path);
                }
                Err(err) => error!("export json failed: {err}"),
            },
            _ => {}
        },
        InputMode::QuitConfirm => match key.code {
            KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => return true,
            KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                app.close_quit_confirm();
            }
            _ => {}
        },
        InputMode::Filter => match key.code {
            KeyCode::Enter => app.apply_filter(),
            KeyCode::Esc => app.cancel_filter(),
            KeyCode::Backspace => app.backspace_filter(),
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                app.filter_edit.clear();
            }
            KeyCode::Char(ch) => app.push_filter_char(ch),
            _ => {}
        },
        InputMode::Columns => match key.code {
            KeyCode::Esc => app.close_columns(),
            KeyCode::Char('q') => app.open_quit_confirm(),
            KeyCode::Char('m') => app.close_columns(),
            KeyCode::Up => app.previous_column(),
            KeyCode::Down => app.next_column(),
            KeyCode::Enter | KeyCode::Char(' ') => app.toggle_column(),
            _ => {}
        },
        InputMode::Help => match key.code {
            KeyCode::Esc => app.close_help(),
            KeyCode::Char('q') => app.open_quit_confirm(),
            KeyCode::Char('?') | KeyCode::Char('h') => app.close_help(),
            KeyCode::Char('L') | KeyCode::Char('l') => app.open_legend(),
            KeyCode::Up => app.help_scroll_up(1),
            KeyCode::Down => app.help_scroll_down(1),
            KeyCode::PageUp => app.help_scroll_up(5),
            KeyCode::PageDown => app.help_scroll_down(5),
            _ => {}
        },
        InputMode::Legend => match key.code {
            KeyCode::Esc => app.close_legend(),
            KeyCode::Char('q') => app.open_quit_confirm(),
            KeyCode::Char('L') | KeyCode::Char('l') => app.close_legend(),
            KeyCode::Up => app.previous_cursor(ui::legend_len()),
            KeyCode::Down => app.next_cursor(ui::legend_len()),
            _ => {}
        },
        InputMode::Watchlist => match key.code {
            KeyCode::Esc => app.close_watchlist(),
            KeyCode::Char('q') => app.open_quit_confirm(),
            KeyCode::Char('W') | KeyCode::Char('w') => app.close_watchlist(),
            KeyCode::Up => app.previous_watchlist_item(),
            KeyCode::Down => app.next_watchlist_item(),
            KeyCode::PageUp => app.watchlist_page_up(10),
            KeyCode::PageDown => app.watchlist_page_down(10),
            KeyCode::Char('a') => {
                app.add_watchlist_from_selected(indices);
            }
            KeyCode::Char('e') => {
                app.toggle_watchlist_enabled_selected();
            }
            KeyCode::Char('n') => {
                app.toggle_watchlist_notify_selected();
            }
            KeyCode::Char('d') => {
                app.delete_watchlist_selected();
            }
            KeyCode::Char('s') => {
                app.save_watchlist();
            }
            _ => {}
        },
        InputMode::Config => match key.code {
            KeyCode::Esc if app.config_editing => {
                app.cancel_config_edit();
            }
            KeyCode::Esc => app.close_config(),
            KeyCode::Char('q') if !app.config_editing => app.open_quit_confirm(),
            KeyCode::Char('w') | KeyCode::Char('S') if !app.config_editing => {
                app.save_config();
            }
            KeyCode::Up if !app.config_editing => {
                app.previous_config_item();
            }
            KeyCode::Down if !app.config_editing => {
                app.next_config_item();
            }
            KeyCode::Enter if app.config_editing => {
                app.apply_config_edit();
            }
            KeyCode::Enter => app.start_config_edit(),
            KeyCode::Backspace if app.config_editing => {
                app.backspace_config();
            }
            KeyCode::Char('u')
                if key.modifiers.contains(KeyModifiers::CONTROL) && app.config_editing =>
            {
                app.config_edit.clear();
            }
            KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                app.save_config();
            }
            KeyCode::Char(ch) if app.config_editing => {
                app.push_config_char(ch);
            }
            _ => {}
        },
        InputMode::Lookup => match key.code {
            KeyCode::Esc => app.cancel_lookup(),
            KeyCode::Enter => {
                if let Some(req) = app.prepare_lookup_request() {
                    if let Some(channels) = lookup {
                        let _ = channels.req_tx.send(req);
                    } else {
                        app.apply_lookup_error("Lookup unavailable".to_string());
                    }
                }
            }
            KeyCode::Backspace => app.backspace_lookup(),
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                app.lookup_input.clear();
            }
            KeyCode::Char(ch) => app.push_lookup_char(ch),
            _ => {}
        },
    }
    false
}

fn is_draw_due(now: SystemTime, last_draw: Option<SystemTime>, interval: Duration) -> bool {
    if interval.is_zero() {
        return true;
    }
    match last_draw {
        Some(last) => now
            .duration_since(last)
            .map(|d| d >= interval)
            .unwrap_or(true),
        None => true,
    }
}

fn send_feed_update(feed_updates: &Option<Sender<Vec<String>>>, urls: Option<Vec<String>>) {
    let (Some(tx), Some(urls)) = (feed_updates.as_ref(), urls) else {
        return;
    };
    if !urls.is_empty() {
        let _ = tx.send(urls);
    }
}

fn toggle_favorite(app: &mut App, indices: &[usize]) {
    if !app.toggle_favorite_selected(indices) {
        return;
    }

    let Some(path) = app.favorites_path() else {
        return;
    };

    match storage::save_favorites(path, &app.favorites) {
        Ok(_) => debug!("favorites saved {}", path.display()),
        Err(err) => error!("favorites save failed: {err}"),
    }
}

pub struct RouteChannels {
    pub req_tx: Sender<Vec<RouteRequest>>,
    pub res_rx: Receiver<RouteMessage>,
}

pub struct LookupChannels {
    pub req_tx: Sender<LookupRequest>,
    pub res_rx: Receiver<LookupMessage>,
}

fn handle_mouse(app: &mut App, indices: &[usize], mouse: MouseEvent) {
    if app.input_mode != InputMode::Normal {
        return;
    }
    match mouse.kind {
        MouseEventKind::ScrollUp => {
            app.previous_row(indices.len());
            app.update_selection_key(indices);
        }
        MouseEventKind::ScrollDown => {
            app.next_row(indices.len());
            app.update_selection_key(indices);
        }
        MouseEventKind::Down(MouseButton::Left) => {
            if let Some(row) = app.table_row_at(mouse.row) {
                app.select_row(row, indices.len());
                app.update_selection_key(indices);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::is_draw_due;
    use std::time::{Duration, SystemTime};

    #[test]
    fn draw_due_when_interval_zero() {
        assert!(is_draw_due(SystemTime::now(), None, Duration::from_secs(0)));
    }

    #[test]
    fn draw_due_when_elapsed() {
        let now = SystemTime::now();
        let last = now - Duration::from_secs(2);
        assert!(is_draw_due(now, Some(last), Duration::from_secs(1)));
        assert!(!is_draw_due(now, Some(last), Duration::from_secs(5)));
    }
}
