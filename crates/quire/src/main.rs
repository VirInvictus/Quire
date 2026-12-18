//! Quire: a Soulver-style notepad calculator for Linux.
//!
//! Plain GTK4, Kanagawa Dragon through vir-gtk, engine in quire-eval.

mod answers;
mod currency;
mod cursor;
mod fonts;
mod lists;
mod page;
mod refs;
mod renderer;
mod settings;
mod styles;
mod templates;
mod view;
mod window;

use gtk4::prelude::*;

/// App stylesheet, spliced with the active Kanagawa palette on every
/// dark/light flip. Tokens are vir-gtk's `%NAME%` replacements.
/// Column tone and hairline are painted by the answers renderer, not
/// here. No `line-height`: GTK clips TextView ascenders whenever the
/// property is set (verified at 150% and a 24px value); the cursor
/// color comes from the style scheme's `cursor` style.
const APP_CSS: &str = "\
textview.quire-editor {
  background-color: %BG_VIEW%;
  color: %FG%;
  font-family: \"JetBrains Mono\", monospace;
  font-size: 20px;
}

/* identical metrics on the answers column: its cells are measured
   against the view's line boxes, and a font mismatch clips glyph
   tops */
.quire-answers {
  font-family: \"JetBrains Mono\", monospace;
  font-size: 20px;
}

/* the live selection sum: quiet subtitle under the title */
.quire-selection-sum {
  font-size: 11px;
  color: %FG_DIM%;
}";

fn resplice() {
    use vir_gtk::theme::{base_css, install_app_stylesheet, install_stylesheet};
    let palette = active_palette();
    install_stylesheet(&base_css(&palette));
    install_app_stylesheet(&palette.replace_tokens(APP_CSS));
}

pub fn active_palette() -> vir_gtk::theme::Palette {
    if vir_gtk::portal::is_dark() {
        vir_gtk::theme::Palette::dragon()
    } else {
        vir_gtk::theme::Palette::lotus()
    }
}

fn main() -> gtk4::glib::ExitCode {
    // fonts land before GTK builds its font map inside run(), so a
    // first run renders in JetBrains Mono without a restart
    fonts::ensure_installed();

    let app = gtk4::Application::builder()
        .application_id("io.github.virinvictus.Quire")
        // the desktop entry advertises .quire files: the binary must
        // accept one on the command line (Exec=quire %f)
        .flags(gtk4::gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    // one-time process setup, in startup: re-activating a running
    // Quire re-enters activate, and everything here must run exactly
    // once or signal handlers stack, glib-compile-schemas respawns,
    // and the manager search paths re-append
    app.connect_startup(|app| {
        use vir_gtk::portal;
        portal::init(None, None, true);
        portal::connect_dark_changed(app, |dark| {
            resplice();
            // the flip re-styles everything CSS cannot reach: the
            // buffer's scheme, the cursor band, the answers column
            if let Some(win) = crate::window::live_window() {
                win.page().apply_theme(dark);
            }
        });
        resplice();

        // schema, language spec, and schemes must be in place before
        // the first window and buffer ask for them - and settings
        // before the currency cache reads its GSettings interval
        // (currency::ensure -> stale -> settings::get aborts on an
        // uninstalled schema)
        settings::install();
        styles::install();
        currency::ensure();
    });

    app.connect_activate(|app| {
        // re-activation raises the existing window: the single-window
        // model is the Phase 4 decision (roadmap.md), not spec text
        if let Some(win) = crate::window::live_window() {
            win.window().present();
            return;
        }
        crate::window::remember_live(std::rc::Rc::new(window::QuireWindow::new(app)));
    });

    app.connect_open(|app, files, _| {
        let win = match crate::window::live_window() {
            Some(win) => {
                win.window().present();
                win
            }
            None => {
                let win = std::rc::Rc::new(window::QuireWindow::new(app));
                crate::window::remember_live(win.clone());
                win
            }
        };
        // one sheet per window: the LAST file drives it (the desktop
        // entry passes exactly one; stacked CLI files would otherwise
        // stack discard dialogs), through the unsaved-changes guard
        if let Some(file) = files.last()
            && let Some(path) = file.path()
        {
            win.open_path(path.to_string_lossy().to_string());
        }
    });

    app.run()
}
