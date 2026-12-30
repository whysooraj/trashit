use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui::app::{App, Modal, Tab};

pub fn handle_key(app: &mut App, key: KeyEvent) {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        app.should_quit = true;
        return;
    }

    if app.search_mode {
        handle_search_key(app, key);
        return;
    }

    match &app.modal {
        Modal::None => handle_main_key(app, key),
        Modal::Help => handle_help_key(app, key),
        Modal::ThemePicker { .. } => handle_theme_key(app, key),
        Modal::SourceFilter { .. } => handle_source_key(app, key),
        Modal::Export { .. } => handle_export_key(app, key),
        Modal::RemoveConfirm { .. } => handle_remove_key(app, key),
    }
}

fn handle_search_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => {
            app.search_query.clear();
            app.search_mode = false;
            app.recompute_visible();
        }
        KeyCode::Enter => {
            app.search_mode = false;
        }
        KeyCode::Backspace => {
            app.search_query.pop();
            app.recompute_visible();
        }
        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.search_query.push(c);
            app.recompute_visible();
        }
        _ => {}
    }
}

fn handle_main_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => {
            if !app.search_query.is_empty() {
                app.search_query.clear();
                app.recompute_visible();
            } else {
                app.should_quit = true;
            }
        }
        KeyCode::Char('q') => app.should_quit = true,
        KeyCode::Char('j') | KeyCode::Down => app.move_selection(1),
        KeyCode::Char('k') | KeyCode::Up => app.move_selection(-1),
        KeyCode::Char('g') | KeyCode::Home => app.select_top(),
        KeyCode::Char('G') | KeyCode::End => app.select_bottom(),
        KeyCode::PageDown => app.move_selection(app.page_size.max(1) as isize),
        KeyCode::PageUp => app.move_selection(-(app.page_size.max(1) as isize)),
        KeyCode::Tab => app.next_tab(),
        KeyCode::BackTab => app.prev_tab(),
        KeyCode::Char('1') => app.set_tab(Tab::All),
        KeyCode::Char('2') => app.set_tab(Tab::Gui),
        KeyCode::Char('3') => app.set_tab(Tab::Cli),
        KeyCode::Char('4') => app.set_tab(Tab::Infra),
        KeyCode::Char('5') => app.set_tab(Tab::Pinned),
        KeyCode::Char('6') => app.set_tab(Tab::Marked),
        KeyCode::Char('s') => app.cycle_sort(),
        KeyCode::Char('S') => app.cycle_sort_rev(),
        KeyCode::Char('/') => {
            app.search_mode = true;
        }
        KeyCode::Char(' ') => app.toggle_mark_selected(),
        KeyCode::Char('a') => app.mark_all_visible(),
        KeyCode::Char('c') => app.clear_marks(),
        KeyCode::Char('u') => app.undo_mark(),
        KeyCode::Char('p') => app.toggle_pin_selected(),
        KeyCode::Char('t') => app.open_theme_picker(),
        KeyCode::Char('f') => app.open_source_filter(),
        KeyCode::Char('e') => app.open_export(),
        KeyCode::Char('d') | KeyCode::Enter => app.open_remove_confirm(),
        KeyCode::Char('?') => app.modal = Modal::Help,
        KeyCode::Char('r') => {
            app.recompute_visible();
            app.set_toast("View re-sorted (re-run trashit to rescan)", false);
        }
        _ => {}
    }
}

fn handle_help_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('?') | KeyCode::Enter => {
            app.modal = Modal::None;
        }
        _ => {}
    }
}

fn handle_theme_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Char('j') | KeyCode::Down => app.preview_theme(1),
        KeyCode::Char('k') | KeyCode::Up => app.preview_theme(-1),
        KeyCode::Enter => app.confirm_theme(),
        KeyCode::Esc | KeyCode::Char('q') => app.cancel_theme(),
        _ => {}
    }
}

fn handle_source_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Char('j') | KeyCode::Down => app.move_source_filter(1),
        KeyCode::Char('k') | KeyCode::Up => app.move_source_filter(-1),
        KeyCode::Char(' ') | KeyCode::Enter => app.toggle_source_filter(),
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('f') => app.modal = Modal::None,
        _ => {}
    }
}

fn handle_export_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Char('l') | KeyCode::Right | KeyCode::Tab => app.cycle_export_format(1),
        KeyCode::Char('h') | KeyCode::Left | KeyCode::BackTab => app.cycle_export_format(-1),
        KeyCode::Enter => app.perform_export(),
        KeyCode::Esc | KeyCode::Char('q') => app.modal = Modal::None,
        _ => {}
    }
}

fn handle_remove_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Enter | KeyCode::Char('y') => app.confirm_remove_emit(),
        KeyCode::Char('x') => app.confirm_remove_execute(),
        KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('q') => app.modal = Modal::None,
        _ => {}
    }
}
