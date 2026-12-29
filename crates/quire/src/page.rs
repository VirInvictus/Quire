//! The editor page: one buffer, one sheet view, one answers column,
//! and the document operations around them (open, save, external
//! change monitoring).

use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use sourceview5::prelude::*;

use gtk4::prelude::TextViewExt;

use crate::answers;
use crate::renderer::AnswersRenderer;
use quire_eval::{SheetIndex, index_sheet};

/// Fired after each evaluation burst with the fresh sheet index.
type ReindexCallback = Box<dyn Fn(&SheetIndex)>;

use crate::styles;

/// First-run content: the tour. Every computational line must
/// evaluate (pinned by the test below) - a welcome sheet with an
/// error cell is a broken first impression.
pub(crate) const WELCOME_SHEET: &str = "\
# Welcome to Quire

// notes, lists, and math share one plain-text sheet, and every
// expression answers on its own line - live, as you type.

- lists read as markdown; Enter continues them
- [ ] checklists tick with Ctrl+click
- math just calculates
- edit anything below and the answers follow

## Percents, the way you say them
200 + 15%
240 - 10%
15% of 80
answer * 2
220 is 10% on what
30 is what percent of 200

## Math, the way you jot it
2pi
3(4 + 5)

## Variables, references, and totals
rent = 950 @fixed
groceries = 320 @fixed
fun = 150 @fun
total @fixed
total @fun
total

## Recurring amounts
950/month
60/quarter
950/month * 12 months

## Units come built in
5 kg + 300 g
2 hours + 30 minutes
26.2 miles -> km

## Functions
twice(x) = x * 2
twice(21)
2 kg + twice(2 kg)
rate(x) = x / 100
rate(40) of 90

## Recursion
fact(0) = 1
fact(n) = n * fact(n - 1)
fact(6)

## Currency, offline-first
// uncomment once rates are loaded (menu: Refresh currency rates):
// 50 USD -> EUR   // 46.5 €

## Dates
3 weeks from today
90 minutes from now
6 months ago

## Line references
&12 * 2
// refs point up by default; point one DOWN and it still answers -
// the sheet re-evaluates until every line is settled
&67 * 2
4 * 50
// move the caret onto a line with &N: its targets band; sit on a
// targeted line and the referencing tokens tint

## Mix words with math
50 apples at 3 each
2 coffees plus 1 tea
the sample weighs 0.101 g

## A formula worth keeping
// compound interest, one line: 1000 at 7% for 10 years
1000 * 1.07 ^ 10

## Where to go next
// the menu ships worked templates: a mortgage walkthrough whose
// headline cites its own derivation, a freelance invoice, a budget
// with variance, a portfolio, a trip planner, and a scientist's lab
// notebook (the two dev stress sheets ride behind QUIRE_DEBUG=1)

## Hand-typed price snapshots
aapl = 10 * 190 @ 2026-10-06 @stocks
msft = 4 * 410 @ 2026-10-06 @stocks
bonds = 5000 @bonds
total @stocks
whole = total

## Editing
// Ctrl+click a math line for its step-by-step breakdown
// Tab completes a variable or unit name; Ctrl+C copies the answer
// Ctrl+B jumps to a definition; Ctrl+L toggles line numbers
// the Outline button lists headings and every defined name
// Alt+Up/Down cycles a line's format (fixed decimals, hex, bin)
// &N references line N's answer and follows it when lines shift
// drag any text file onto the window to open it
// the menu sets how many decimals answers show
// errors underline the broken token: hover the red cell for the
// full message - try uncommenting this one:
// 3 kg + 5 m

// this sheet is yours - edit it, or start fresh with Ctrl+N
";

/// The selection-sum callback: `Some(formatted sum)` while the
/// selection covers two or more answered lines, `None` otherwise.
type SelectionSumFn = Box<dyn Fn(Option<String>)>;

type ReloadCallback = Box<dyn Fn(Result<(), String>)>;

struct BoundFile {
    file: gio::File,
    etag: Option<glib::GString>,
}

struct CopyExpression {
    line_index: usize,
    source: Option<String>,
}

pub struct QuirePage {
    pub view: sourceview5::View,
    buffer: sourceview5::Buffer,
    renderer: AnswersRenderer,
    file: RefCell<Option<BoundFile>>,
    monitor: RefCell<Option<gio::FileMonitor>>,
    on_reload: RefCell<Option<ReloadCallback>>,
    /// guard so the file monitor ignores the app's own writes
    loading: Cell<bool>,
    /// called after each evaluation burst with the fresh sheet index
    on_reindex: RefCell<Option<ReindexCallback>>,
    /// The displayed answers and the raw outcomes from that evaluation.
    answers: RefCell<answers::Evaluation>,
    copy_expression: RefCell<Option<CopyExpression>>,
    copy_expression_action: gio::SimpleAction,
    #[cfg(test)]
    evaluation_count: Cell<usize>,
    /// per-line answer formats (Alt+Up/Down), keyed by line number;
    /// the choice rides the NUMBER, so it shifts with edits until the
    /// stable line-ids gate lands
    formats: RefCell<std::collections::HashMap<u32, answers::LineFormat>>,
    /// self-updating &N refs: one invisible right-gravity mark per
    /// referenced line, keyed by label (the digits displayed). The
    /// bool is the clamped flag (a forward reference waiting for its
    /// line; see refs.rs). Marks ride every edit inside the buffer's
    /// btree; the end of each user edit renumbers what drifted.
    ref_marks: RefCell<std::collections::HashMap<u32, (gtk4::TextMark, bool)>>,
    /// the evaluation handler id, blocked while the renumber splices
    /// apply so the pipeline never sees its own output
    changed_handler: RefCell<Option<glib::SignalHandlerId>>,
    /// the cursor-line highlight: a full-height background tag applied
    /// to the caret's line, plus the line it last painted
    cursor_tag: sourceview5::Tag,
    cursor_line: Cell<i32>,
    /// the caret-focus reference highlight (#45): a full-height band
    /// on each line the caret's `&N` tokens point at, and a tint on
    /// the `&N` tokens on lines referencing the caret's line
    ref_target_tag: sourceview5::Tag,
    ref_span_tag: sourceview5::Tag,
    ref_signature: RefCell<crate::refs::RefHighlight>,
    /// the selection-sum callback (#46): Some(formatted sum) while a
    /// multi-line selection covers 2+ answered lines, None otherwise
    on_selection_sum: RefCell<Option<SelectionSumFn>>,
    /// the (line, span) set the error highlights were last painted
    /// from; identical sets skip the teardown/rebuild
    error_signature: RefCell<Vec<(u32, usize, usize)>>,
}

impl QuirePage {
    pub fn new() -> Rc<Self> {
        let buffer = sourceview5::Buffer::new(None::<&gtk4::TextTagTable>);
        let lang = styles::language();
        buffer.set_language(lang.as_ref());
        buffer.set_highlight_syntax(lang.is_some());
        if let Some(scheme) = styles::scheme(vir_gtk::portal::is_dark()) {
            buffer.set_style_scheme(Some(&scheme));
        }

        let view = sourceview5::View::with_buffer(&buffer);
        view.set_wrap_mode(gtk4::WrapMode::Word);
        // breathing room; the answers column lives at the right edge
        view.set_top_margin(16);
        view.set_bottom_margin(16);
        view.set_left_margin(18);
        view.set_right_margin(6);
        view.add_css_class("quire-editor");

        let renderer = AnswersRenderer::with_buffer(&buffer);
        let gutter = sourceview5::prelude::ViewExt::gutter(&view, gtk4::TextWindowType::Right);
        gutter.insert(&renderer, 0);

        let page = Rc::new(Self {
            view: view.clone(),
            buffer: buffer.clone(),
            renderer,
            file: RefCell::new(None),
            monitor: RefCell::new(None),
            on_reload: RefCell::new(None),
            loading: Cell::new(false),
            on_reindex: RefCell::new(None),
            answers: RefCell::new(answers::Evaluation::default()),
            copy_expression: RefCell::new(None),
            copy_expression_action: gio::SimpleAction::new("copy-expression", None),
            #[cfg(test)]
            evaluation_count: Cell::new(0),
            formats: RefCell::new(std::collections::HashMap::new()),
            ref_marks: RefCell::new(std::collections::HashMap::new()),
            changed_handler: RefCell::new(None),
            cursor_tag: sourceview5::Tag::new(Some("quire-cursor-line")),
            cursor_line: Cell::new(-1),
            ref_target_tag: sourceview5::Tag::new(Some("quire-ref-target")),
            ref_span_tag: sourceview5::Tag::new(Some("quire-ref-span")),
            ref_signature: RefCell::new(crate::refs::RefHighlight::default()),
            on_selection_sum: RefCell::new(None),
            error_signature: RefCell::new(Vec::new()),
        });
        Self::wire_evaluation(&page, &buffer);
        Self::wire_reference_edits(&page);
        Self::wire_answer_tooltips(&page);
        Self::wire_selection(&page, &buffer);
        Self::wire_copy_expression(&page);
        // one delayed repaint: on a very first run the fonts were
        // installed moments ago and the earliest frames can resolve
        // text against a cold font cache; repainting once the map is
        // warm makes the column correct without a restart
        let repaint = page.renderer.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
            repaint.queue_draw()
        });
        page.load(WELCOME_SHEET);
        page
    }

    /// The buffer, for signal wiring outside the page.
    pub fn buffer(&self) -> &sourceview5::Buffer {
        &self.buffer
    }

    /// The document file backing this sheet, if saved or opened.
    pub fn file(&self) -> Option<gio::File> {
        self.file.borrow().as_ref().map(|bound| bound.file.clone())
    }

    /// The sheet's display name: the file's basename or "Untitled".
    pub fn display_name(&self) -> String {
        self.file()
            .and_then(|file| file.basename())
            .map(|b| b.to_string_lossy().to_string())
            .unwrap_or_else(|| "Untitled".to_string())
    }

    pub fn is_modified(&self) -> bool {
        self.buffer.is_modified()
    }

    /// Replace the current sheet with untitled text.
    pub fn load(self: &Rc<Self>, text: &str) {
        self.load_sheet(text, None);
    }

    fn load_sheet(self: &Rc<Self>, text: &str, file: Option<BoundFile>) {
        self.loading.set(true);
        self.buffer.set_text(text);
        // per-line format overrides belong to the OLD sheet's line
        // numbers: a new sheet starts clean, and the error-signature
        // memo must follow (the loaded text's errors are a new set)
        self.formats.borrow_mut().clear();
        *self.error_signature.borrow_mut() = Vec::new();
        self.rebuild_ref_marks(text);
        self.buffer.set_modified(false);
        self.loading.set(false);
        *self.file.borrow_mut() = file;
        self.watch(self.file().as_ref());
        // set_text wiped every tag including the cursor band: the -1
        // reset forces refresh_cursor_line to re-apply at line 0
        self.cursor_line.set(-1);
        self.refresh_answers();
        self.refresh_cursor_line();
    }

    /// Save the sheet to `file`; returns the IO error message on
    /// failure. Marks the buffer clean and moves the document there.
    pub fn save_to(self: &Rc<Self>, file: &gio::File) -> Result<(), String> {
        const CONFLICT: &str = "The file changed on disk. Use Save As to keep your edits.";
        let binding = self.file.borrow();
        let expected_etag = match binding.as_ref().filter(|bound| bound.file.equal(file)) {
            Some(bound) => Some(bound.etag.as_deref().ok_or(
                "Quire could not verify the file’s revision. Use Save As to keep your edits.",
            )?),
            None => None,
        };
        if expected_etag.is_some() {
            // GIO's replacement can create a missing file even when
            // given an expected ETag. Check for a prior deletion too.
            file.query_info(
                "etag::value",
                gio::FileQueryInfoFlags::NONE,
                gio::Cancellable::NONE,
            )
            .map_err(|error| {
                if error.matches(gio::IOErrorEnum::NotFound) {
                    CONFLICT.into()
                } else {
                    error.to_string()
                }
            })?;
        }
        let text = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), true);
        self.loading.set(true);
        let result = file.replace_contents(
            text.as_bytes(),
            expected_etag,
            false,
            gio::FileCreateFlags::REPLACE_DESTINATION,
            gio::Cancellable::NONE,
        );
        self.loading.set(false);
        drop(binding);
        match result {
            Ok(etag) => {
                *self.file.borrow_mut() = Some(BoundFile {
                    file: file.clone(),
                    etag,
                });
                self.buffer.set_modified(false);
                self.watch(Some(file));
                Ok(())
            }
            Err(error) if error.matches(gio::IOErrorEnum::WrongEtag) => Err(CONFLICT.into()),
            Err(error) => Err(error.to_string()),
        }
    }

    /// Read `file` and load it; returns the IO error message on
    /// failure.
    pub fn open(self: &Rc<Self>, file: &gio::File) -> Result<(), String> {
        let (text, bound) = read_sheet(file)?;
        self.load_sheet(&text, Some(bound));
        Ok(())
    }

    /// Start a new empty sheet with no file behind it.
    pub fn reset_to_new(self: &Rc<Self>) {
        self.load("");
    }

    pub fn set_on_reload(&self, callback: impl Fn(Result<(), String>) + 'static) {
        *self.on_reload.borrow_mut() = Some(Box::new(callback));
    }

    /// Watch `file` for out-of-app writes: reload while the sheet is
    /// clean, stand down while dirty.
    fn watch(self: &Rc<Self>, file: Option<&gio::File>) {
        let Some(file) = file else {
            *self.monitor.borrow_mut() = None;
            return;
        };
        match file.monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
            Ok(monitor) => {
                let page = Rc::downgrade(self);
                monitor.connect_changed(move |_monitor, _other, _file, event| {
                    let Some(page) = page.upgrade() else { return };
                    if page.loading.get() || page.buffer.is_modified() {
                        return;
                    }
                    // only real content changes reload: attribute
                    // churn and deletions are not edits
                    if !matches!(
                        event,
                        gio::FileMonitorEvent::ChangesDoneHint
                            | gio::FileMonitorEvent::Created
                            | gio::FileMonitorEvent::MovedIn
                    ) {
                        return;
                    }
                    let Some(file) = page.file() else { return };
                    let result = page.reload_if_changed(&file);
                    if let Some(callback) = page.on_reload.borrow().as_ref() {
                        match result {
                            Ok(false) => {}
                            Ok(true) => callback(Ok(())),
                            Err(error) => callback(Err(error)),
                        }
                    }
                });
                *self.monitor.borrow_mut() = Some(monitor);
            }
            Err(_) => {
                *self.monitor.borrow_mut() = None;
            }
        }
    }

    fn reload_if_changed(self: &Rc<Self>, file: &gio::File) -> Result<bool, String> {
        let (text, bound) = read_sheet(file)?;
        let current = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), true);
        // A save's own events arrive asynchronously. Keep the current
        // buffer and its history if the disk still contains the same text.
        if text == current.as_str() {
            let mut binding = self.file.borrow_mut();
            let revision_changed = binding.as_ref().is_some_and(|old| old.etag != bound.etag);
            *binding = Some(bound);
            return Ok(revision_changed);
        }
        self.load_sheet(&text, Some(bound));
        self.renderer.queue_draw();
        Ok(true)
    }

    /// Editing-key behaviors on the view: Tab completes the word
    /// before the cursor when exactly one bound variable matches;
    /// Ctrl+C with no selection copies the current line's answer;
    /// Ctrl+B jumps to the nearest definition above.
    pub fn wire_editing_keys(self: &Rc<Self>) {
        let controller = gtk4::EventControllerKey::new();
        controller.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let page = Rc::downgrade(self);
        controller.connect_key_pressed(move |_controller, keyval, _code, state| {
            let Some(page) = page.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let ctrl = state.contains(gtk4::gdk::ModifierType::CONTROL_MASK);
            let name = keyval.name().map(|n| n.to_string());

            if ctrl && name.as_deref() == Some("c") && !page.buffer.has_selection() {
                let line = page.cursor_iter().line() as u32 + 1;
                if let Some(cell) = page.answer_for_line(line) {
                    // region alignment pads integer cells to the
                    // decimal-point column: the clipboard takes the
                    // VALUE, not the visual padding
                    page.copy_to_clipboard(cell.text.trim_end());
                    return glib::Propagation::Stop;
                }
                return glib::Propagation::Proceed;
            }

            if ctrl && name.as_deref() == Some("b") {
                if let Some(word) = page.word_at_cursor() {
                    let cursor_line = page.cursor_iter().line() as usize + 1;
                    if let Some((line, _)) = page
                        .index()
                        .assignments
                        .into_iter()
                        .rfind(|(l, n)| n == &word && *l < cursor_line)
                    {
                        page.goto_line(line);
                        return glib::Propagation::Stop;
                    }
                }
                return glib::Propagation::Proceed;
            }

            let alt = state.contains(gtk4::gdk::ModifierType::ALT_MASK);
            if alt && !ctrl && matches!(name.as_deref(), Some("Up") | Some("Down")) {
                let next = name.as_deref() == Some("Up");
                page.cycle_line_format(next);
                return glib::Propagation::Stop;
            }

            if name.as_deref() == Some("Tab") && !ctrl && page.complete_variable() {
                return glib::Propagation::Stop;
            }

            // Enter continues a list only on the editor's terms: a
            // plain Return (no modifiers, no selection) on a line the
            // engine classifies as Text. Math lines, headings, and
            // comments fall through to the default newline so the
            // sheet keeps evaluating.
            let plain_return = (name.as_deref() == Some("Return")
                || name.as_deref() == Some("KP_Enter"))
                && !ctrl
                && !state.contains(gtk4::gdk::ModifierType::SHIFT_MASK)
                && !state.contains(gtk4::gdk::ModifierType::ALT_MASK);
            if plain_return && !page.buffer.has_selection() && page.continue_list() {
                return glib::Propagation::Stop;
            }

            glib::Propagation::Proceed
        });
        self.view.add_controller(controller);
    }

    /// Update the selection sum and expression-copy action when either
    /// selection mark moves.
    fn wire_selection(page: &Rc<Self>, buffer: &sourceview5::Buffer) {
        let page = Rc::downgrade(page);
        // BOTH marks: keyboard extension and mouse drags move only
        // `insert` (the bound sits at the press anchor); double-click
        // drags and Ctrl+A move `selection_bound`. A selection change
        // always moves at least one of the pair.
        buffer.connect_mark_set(move |_, _location, mark| {
            if !matches!(
                mark.name().as_deref(),
                Some("insert") | Some("selection_bound")
            ) {
                return;
            }
            let Some(page) = page.upgrade() else { return };
            page.refresh_selection_sum();
            page.refresh_copy_expression();
        });
    }

    fn wire_copy_expression(page: &Rc<Self>) {
        let action = &page.copy_expression_action;
        action.set_enabled(false);
        let weak_page = Rc::downgrade(page);
        action.connect_activate(move |_, _| {
            let Some(page) = weak_page.upgrade() else {
                return;
            };
            let source = page
                .copy_expression
                .borrow()
                .as_ref()
                .and_then(|copy| copy.source.clone());
            if let Some(source) = source {
                page.copy_to_clipboard(&source);
            }
        });
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(action);
        page.view.insert_action_group("quire", Some(&actions));

        let menu = gio::Menu::new();
        let item = gio::MenuItem::new(Some("Copy as Expression"), Some("quire.copy-expression"));
        item.set_attribute_value("hidden-when", Some(&"action-disabled".to_variant()));
        menu.append_item(&item);
        page.view.set_extra_menu(Some(&menu));
    }

    fn refresh_copy_expression(&self) {
        if self.buffer.has_selection() {
            self.copy_expression_action.set_enabled(false);
            return;
        }
        let line_index = self.cursor_iter().line() as usize;
        let available = {
            let mut cached = self.copy_expression.borrow_mut();
            if cached
                .as_ref()
                .is_none_or(|copy| copy.line_index != line_index)
            {
                let source = self
                    .answers
                    .borrow()
                    .lines
                    .get(line_index)
                    .and_then(|line| line.outcome.as_ref())
                    .and_then(quire_eval::Outcome::as_sheet_expression);
                *cached = Some(CopyExpression { line_index, source });
            }
            cached.as_ref().is_some_and(|copy| copy.source.is_some())
        };
        self.copy_expression_action.set_enabled(available);
    }

    /// Sum the answered lines touched by the selection using the
    /// outcomes that built the current answers column.
    fn refresh_selection_sum(&self) {
        let sum = self.buffer.selection_bounds().and_then(|(start, end)| {
            let first_line = start.line() as usize + 1;
            // GTK gives an exclusive end. At column zero it belongs to
            // the line after the last selected character.
            let last_line = end.line() as usize + usize::from(!end.starts_line());
            quire_eval::sum_evaluated_lines(&self.answers.borrow().lines, first_line, last_line)
        });
        let display = sum.map(|outcome| match outcome {
            quire_eval::Outcome::Value(value) => match crate::settings::answer_decimals() {
                Some(cap) => quire_eval::format_number_with(value, cap),
                None => quire_eval::format_number(value),
            },
            other => other.render(),
        });
        if let Some(f) = self.on_selection_sum.borrow().as_ref() {
            f(display);
        }
    }

    pub fn wire_cursor_line(self: &Rc<Self>, buffer: &sourceview5::Buffer) {
        buffer.tag_table().add(&self.cursor_tag);
        // full-height: the background spans the line's whole height
        // even when the line's text is short
        self.cursor_tag.set_property("background-full-height", true);
        buffer.tag_table().add(&self.ref_target_tag);
        // the target band is full-height like the cursor band; the
        // span tint covers just the &N token
        self.ref_target_tag
            .set_property("background-full-height", true);
        buffer.tag_table().add(&self.ref_span_tag);
        self.refresh_ref_highlight_colors();
        let page = Rc::downgrade(self);
        let refresh = move |page: &std::rc::Weak<QuirePage>| {
            if let Some(page) = page.upgrade() {
                page.refresh_cursor_line();
                page.refresh_ref_highlight();
            }
        };
        let update = {
            let page = page.clone();
            move || refresh(&page)
        };
        buffer.connect_changed(move |_| update());
        let update_mark = {
            let page = page.clone();
            move || refresh(&page)
        };
        buffer.connect_mark_set(move |_, _location, mark| {
            if mark.name().as_deref() == Some("insert") {
                update_mark();
            }
        });
        refresh(&page);
    }

    /// Repaint the band: drop the tag from the previous line, apply
    /// it across the caret's line (start of line to start of the
    /// next; the full-height flag paints the line's own height).
    /// The dark/light flip re-styles everything CSS cannot reach:
    /// the buffer's style scheme (syntax colors and the scheme-sourced
    /// answer-cell colors), and the cursor band's tag. TextTag
    /// property changes repaint the tagged ranges, so the current
    /// line's band updates with the tag.
    pub(crate) fn apply_theme(&self, dark: bool) {
        if let Some(scheme) = crate::styles::scheme(dark) {
            self.buffer.set_style_scheme(Some(&scheme));
        }
        let palette = crate::active_palette();
        let rgba = gtk4::gdk::RGBA::parse(palette.bg_card)
            .unwrap_or(gtk4::gdk::RGBA::new(0.0, 0.0, 0.0, 0.0));
        self.cursor_tag.set_property("background-rgba", rgba);
        self.refresh_ref_highlight_colors();
        self.renderer.queue_draw();
    }

    /// The two reference-highlight tints ride the active palette's
    /// accent (the same accent the focus rings use): the target band
    /// sits quieter than the token tint so the caret's own targets
    /// read as context, not attention.
    fn refresh_ref_highlight_colors(&self) {
        let palette = crate::active_palette();
        let mut band = gtk4::gdk::RGBA::parse(palette.accent)
            .unwrap_or(gtk4::gdk::RGBA::new(0.0, 0.0, 0.0, 0.0));
        band.set_alpha(0.20);
        self.ref_target_tag.set_property("background-rgba", band);
        let mut span = band;
        span.set_alpha(0.34);
        self.ref_span_tag.set_property("background-rgba", span);
    }

    /// The caret-focus reference highlight: recomputed whenever the
    /// caret's line or the text moves, torn down wholesale when the
    /// plan changes (the error-highlight memo's shape). Runs outside
    /// user actions, so the tags never enter undo history.
    fn refresh_ref_highlight(&self) {
        let line = self.cursor_iter().line() as u32 + 1;
        let text = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), true);
        let plan = crate::refs::ref_highlight(&text, line);
        if *self.ref_signature.borrow() == plan {
            return;
        }
        *self.ref_signature.borrow_mut() = plan.clone();
        let start = self.buffer.start_iter();
        let end = self.buffer.end_iter();
        self.buffer.remove_tag(&self.ref_target_tag, &start, &end);
        self.buffer.remove_tag(&self.ref_span_tag, &start, &end);
        for target in &plan.target_lines {
            let Some(s) = self.buffer.iter_at_line(*target as i32 - 1) else {
                continue;
            };
            let e = self
                .buffer
                .iter_at_line(*target as i32)
                .unwrap_or_else(|| self.buffer.end_iter());
            self.buffer.apply_tag(&self.ref_target_tag, &s, &e);
        }
        for (line, (a, b)) in &plan.referencing_spans {
            let Some(mut s) = self.buffer.iter_at_line(*line as i32 - 1) else {
                continue;
            };
            s.forward_chars(*a as i32);
            let mut e = s;
            e.forward_chars((*b - *a) as i32);
            self.buffer.apply_tag(&self.ref_span_tag, &s, &e);
        }
    }

    fn refresh_cursor_line(&self) {
        let line = self.cursor_iter().line();
        if line == self.cursor_line.get() {
            return;
        }
        let palette = crate::active_palette();
        // a parse failure falls back to fully transparent: an
        // invisible band beats a wrong-colored one
        let rgba = gtk4::gdk::RGBA::parse(palette.bg_card)
            .unwrap_or(gtk4::gdk::RGBA::new(0.0, 0.0, 0.0, 0.0));
        self.cursor_tag.set_property("background-rgba", rgba);
        let bounds = |page: &Self, at: i32| -> Option<(gtk4::TextIter, gtk4::TextIter)> {
            let start = page.buffer.iter_at_line(at)?;
            let end = page
                .buffer
                .iter_at_line(at + 1)
                .unwrap_or_else(|| page.buffer.end_iter());
            Some((start, end))
        };
        let old = self.cursor_line.get();
        if old >= 0
            && let Some((s, e)) = bounds(self, old)
        {
            self.buffer.remove_tag(&self.cursor_tag, &s, &e);
        }
        if let Some((s, e)) = bounds(self, line) {
            self.buffer.apply_tag(&self.cursor_tag, &s, &e);
        }
        self.cursor_line.set(line);
    }

    /// Ctrl+click on a line inspects it: a task-list item's checkbox
    /// toggles, a math line opens its step-by-step breakdown
    /// (spec.md "The breakdown"). Plain clicks are never touched.
    pub fn wire_clicks(self: &Rc<Self>) {
        let click = gtk4::GestureClick::new();
        click.set_button(gtk4::gdk::BUTTON_PRIMARY);
        let page = Rc::downgrade(self);
        click.connect_released(move |gesture, _n, x, y| {
            let Some(page) = page.upgrade() else {
                return;
            };
            if !gesture
                .current_event_state()
                .contains(gtk4::gdk::ModifierType::CONTROL_MASK)
            {
                return;
            }
            let (wx, wy) =
                page.view
                    .window_to_buffer_coords(gtk4::TextWindowType::Widget, x as i32, y as i32);
            let Some(iter) = page.view.iter_at_location(wx, wy) else {
                return;
            };
            let line = iter.line();
            let Some(start) = page.buffer.iter_at_line(line) else {
                return;
            };
            let mut end = start;
            end.forward_to_line_end();
            let raw = page.buffer.text(&start, &end, true).to_string();

            if crate::lists::toggle_task(&raw).is_some() {
                page.toggle_task_at(line, &raw);
                return;
            }
            let kind = quire_eval::parse_sheet(&raw).first().map(|l| l.kind);
            if kind == Some(quire_eval::LineKind::Expression) {
                page.show_breakdown(line as usize + 1, x as i32, y as i32);
            }
        });
        self.view.add_controller(click);
    }

    /// Flip the checkbox on a task line: one character replaced, as
    /// a user action so undo reverses it.
    fn toggle_task_at(&self, line: i32, raw: &str) {
        // the helper returns the inner space/x by CHARS: the old -1
        // arithmetic landed on the `[` and deleted it instead of
        // toggling (the bug the helper's tests pin)
        let Some((box_char, checked)) = crate::lists::task_box_char_offset(raw) else {
            return;
        };
        let Some(mut start) = self.buffer.iter_at_line(line) else {
            return;
        };
        start.forward_chars(box_char as i32);
        let mut end = start;
        if !end.forward_char() {
            return;
        }
        self.buffer.begin_user_action();
        let replacement = if checked { " " } else { "x" };
        self.buffer.delete_interactive(&mut start, &mut end, true);
        self.buffer
            .insert_interactive(&mut start, replacement, true);
        self.buffer.end_user_action();
    }

    /// Open the breakdown popover at a click: the line's operations,
    /// bottom-up, from the engine.
    fn show_breakdown(&self, line_no: usize, x: i32, y: i32) {
        let text = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), true);
        let Some(steps) = quire_eval::explain_sheet_line(&text, line_no) else {
            return;
        };
        let label = gtk4::Label::new(Some(&steps.join("\n")));
        label.add_css_class("monospace");
        label.set_halign(gtk4::Align::Start);
        label.set_margin_top(6);
        label.set_margin_bottom(6);
        label.set_margin_start(8);
        label.set_margin_end(8);
        let pop = gtk4::Popover::new();
        pop.set_child(Some(&label));
        pop.set_pointing_to(Some(&gtk4::gdk::Rectangle::new(x, y, 1, 1)));
        pop.set_parent(&self.view);
        pop.connect_closed(|pop| pop.unparent());
        pop.popup();
    }

    /// Continue the list on the cursor's line: insert the next
    /// marker after a newline, or exit the list when the line is an
    /// empty item. Returns whether Enter was handled; the caller
    /// falls back to the default newline otherwise.
    fn continue_list(&self) -> bool {
        let ins = self.cursor_iter();
        let mut line_start = ins;
        line_start.set_line_offset(0);
        let mut line_end = line_start;
        line_end.forward_to_line_end();
        let line = self.buffer.text(&line_start, &line_end, true).to_string();

        // The engine's shape rule decides what counts as a list
        // line: only Text lines carry markers, and an unbound bare
        // name must not be mistaken for one.
        if quire_eval::Line::new(1, line.as_str()).kind != quire_eval::LineKind::Text {
            return false;
        }
        match crate::lists::list_enter(&line) {
            Some(crate::lists::ListEnter::Continue(prefix)) => {
                self.buffer.begin_user_action();
                let mut at = ins;
                self.buffer
                    .insert_interactive(&mut at, &format!("\n{prefix}"), true);
                self.buffer.end_user_action();
                true
            }
            Some(crate::lists::ListEnter::Exit(start, end)) => {
                // The span is indent + marker + spaces, all ASCII, so
                // the string's byte offsets are iter char offsets.
                self.buffer.begin_user_action();
                let mut from = line_start;
                from.forward_chars(start as i32);
                let mut to = line_start;
                to.forward_chars(end as i32);
                self.buffer.delete_interactive(&mut from, &mut to, true);
                let mut at = self.cursor_iter();
                self.buffer.insert_interactive(&mut at, "\n", true);
                self.buffer.end_user_action();
                true
            }
            None => false,
        }
    }

    /// Re-evaluate the whole sheet on the next GTK frame, once per
    /// burst of changes.
    fn wire_evaluation(page: &Rc<Self>, buffer: &sourceview5::Buffer) {
        // the cursor-line band rides the same buffer lifecycle: wired
        // here so it can never be forgotten when evaluation is wired
        Self::wire_cursor_line(page, buffer);
        let pending = Rc::new(Cell::new(false));
        let tick_scheduled = Rc::new(Cell::new(false));
        let view = page.view.clone();
        let page_weak = Rc::downgrade(page);
        // frame-clock evaluation: the tick runs in the frame's update
        // phase, so the answers land in the SAME frame as the typed
        // text instead of trailing it (an idle at priority 200 paints
        // a frame behind the 120-priority echo frame - the "slight
        // split" from typing). One tick per burst; the coalescing
        // cells batch everything else.
        let handler = buffer.connect_changed(move |_| {
            if pending.replace(true) {
                return;
            }
            if tick_scheduled.replace(true) {
                return;
            }
            // fresh Rc clones per scheduled tick: the outer closure is
            // an Fn and cannot hand its captures to the tick by value
            let view = view.clone();
            let pending = pending.clone();
            let tick_scheduled = tick_scheduled.clone();
            let page = page_weak.clone();
            view.add_tick_callback(move |_, _| {
                tick_scheduled.set(false);
                pending.set(false);
                let Some(page) = page.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                let text = page
                    .buffer
                    .text(&page.buffer.start_iter(), &page.buffer.end_iter(), true)
                    .to_string();
                let debug = std::env::var("QUIRE_DEBUG").as_deref() == Ok("1");
                let started = std::time::Instant::now();
                let (stats, error_count) = page.evaluate_answers(&text);
                if debug {
                    let (width, over) = page.renderer.debug_info();
                    eprintln!(
                        "[quire] {} lines, {} passes{}, column {} px, \
                         {} over-cap, {} errors, {:.1} ms",
                        stats.lines,
                        stats.passes,
                        if stats.capped { " (CAP HIT)" } else { "" },
                        width,
                        over,
                        error_count,
                        started.elapsed().as_secs_f64() * 1000.0,
                    );
                }
                if let Some(f) = page.on_reindex.borrow().as_ref() {
                    f(&index_sheet(&text));
                }
                glib::ControlFlow::Break
            });
        });
        *page.changed_handler.borrow_mut() = Some(handler);
    }

    fn wire_reference_edits(page: &Rc<Self>) {
        let weak = Rc::downgrade(page);
        page.buffer.connect_end_user_action(move |_| {
            let Some(page) = weak.upgrade() else { return };
            if page.loading.get() {
                return;
            }
            // This handler runs before GTK closes the undo group.
            // Generated digit splices belong to the edit that moved
            // the targets, so undo and redo replay them together.
            if crate::settings::follow_refs() {
                page.converge_refs_step();
            } else {
                page.drop_ref_marks();
            }
        });
        for signal in ["undo", "redo"] {
            let weak = Rc::downgrade(page);
            page.buffer.connect_local(signal, true, move |_| {
                if let Some(page) = weak.upgrade() {
                    let text =
                        page.buffer
                            .text(&page.buffer.start_iter(), &page.buffer.end_iter(), true);
                    // GTK has already restored coherent text and labels.
                    // Re-anchor the marks for the next structural edit.
                    page.rebuild_ref_marks(&text);
                }
                None
            });
        }
    }

    /// Renumber references whose target marks moved during the edit.
    fn converge_refs_step(&self) {
        let text = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), true)
            .to_string();
        let line_count = text.lines().count() as u32;
        let table = self.ref_marks.borrow();
        let marks: Vec<crate::refs::MarkState> = table
            .iter()
            .map(|(label, (_, clamped))| crate::refs::MarkState {
                label: *label,
                clamped: *clamped,
            })
            .collect();
        let positions: Vec<(u32, u32)> = table
            .iter()
            .map(|(label, (mark, _))| (*label, self.buffer.iter_at_mark(mark).line() as u32 + 1))
            .collect();
        drop(table);
        let plan = crate::refs::converge(&text, &marks, &positions);
        if plan.has_work() {
            self.apply_ref_plan(&plan, line_count);
        }
    }

    /// Apply a convergence plan: the table changes first (drops free
    /// labels, relabels move, creations anchor), then the digit
    /// splices land in one batch with the evaluation handler
    /// blocked. The edit's GTK undo group is still open.
    fn apply_ref_plan(&self, plan: &crate::refs::Converge, line_count: u32) {
        for label in &plan.drop {
            if let Some((mark, _)) = self.ref_marks.borrow_mut().remove(label) {
                self.buffer.delete_mark(&mark);
            }
        }
        // relabels are a SIMULTANEOUS rename: when refs target
        // consecutive lines the plan chains (25->26, 26->27, ...), and
        // a sequential remove/insert would evict the mark each new
        // key collides with, collapsing the whole table onto one
        // orphaned mark (the mortgage-template bug). Pull every
        // relabeled mark out first, then reinsert under new labels.
        // apply_relabels is the simultaneous rename; the TextMark
        // values move with their entries
        crate::refs::apply_relabels(&mut *self.ref_marks.borrow_mut(), &plan.relabel);
        for state in &plan.create {
            // a clamped forward reference anchors at the last line
            // until its line is born (refs.rs)
            let anchor = if state.clamped {
                line_count.max(1)
            } else {
                state.label
            };
            let mut iter = self.buffer.start_iter();
            iter.set_line(anchor.saturating_sub(1) as i32);
            let mark = self.buffer.create_mark(None::<&str>, &iter, false);
            self.ref_marks
                .borrow_mut()
                .insert(state.label, (mark, state.clamped));
        }
        if plan.edits.is_empty() {
            return;
        }
        let Some(_guard) = RefSpliceGuard::new(self) else {
            return;
        };
        for edit in &plan.edits {
            // byte spans within the line, the same coordinates the
            // pure plan was computed in; digits are ASCII, so the
            // span end is exact
            let Some(mut start) = self
                .buffer
                .iter_at_line_index(edit.line as i32 - 1, edit.span_in_line.0 as i32)
            else {
                continue;
            };
            let mut end = start;
            end.set_line_index(edit.span_in_line.1 as i32);
            self.buffer.delete(&mut start, &mut end);
            self.buffer.insert(&mut start, &edit.digits);
        }
    }

    /// Load/reload: refs read as authored. The old mark set dies
    /// (set_text collapses every mark to offset 0) and a fresh one
    /// anchors at the parsed numbers.
    pub(crate) fn rebuild_ref_marks(&self, text: &str) {
        self.drop_ref_marks();
        if !crate::settings::follow_refs() {
            return;
        }
        let plan = crate::refs::converge(text, &[], &[]);
        self.apply_ref_plan(&plan, text.lines().count() as u32);
    }

    /// Toggle-off (or reset): remove every tracked mark.
    fn drop_ref_marks(&self) {
        for (_, (mark, _)) in self.ref_marks.borrow_mut().drain() {
            self.buffer.delete_mark(&mark);
        }
    }

    /// Hovering a line shows that line's cell FULL text in a
    /// tooltip: the column clips long errors (numbat's messages) and
    /// long answers, and a clipped error is a useless error. The
    /// whole line is the hover target - sheet text included - so the
    /// tooltip never depends on landing inside the narrow column.
    fn wire_answer_tooltips(page: &Rc<Self>) {
        let page = page.clone();
        let view = page.view.clone();
        view.set_has_tooltip(true);
        view.connect_query_tooltip(move |view, x, y, _keyboard, tooltip| {
            let (_, buffer_y) = view.window_to_buffer_coords(gtk4::TextWindowType::Widget, x, y);
            let (line_iter, _) = view.line_at_y(buffer_y);
            let Some(cell) = page.answer_for_line(line_iter.line() as u32 + 1) else {
                return false;
            };
            tooltip.set_text(Some(&cell.text));
            true
        });
    }

    /// Register the callback fired when the selection sum changes:
    /// `Some(formatted sum)` while the selection covers two or more
    /// answered lines, `None` otherwise (spec.md "Results").
    pub fn set_on_selection_sum(&self, f: impl Fn(Option<String>) + 'static) {
        *self.on_selection_sum.borrow_mut() = Some(Box::new(f));
    }

    /// Register the callback fired with a fresh sheet index after
    /// each evaluation pass.
    pub fn set_on_reindex(&self, f: impl Fn(&SheetIndex) + 'static) {
        *self.on_reindex.borrow_mut() = Some(Box::new(f));
    }

    /// The current structural index of the sheet.
    pub fn index(&self) -> SheetIndex {
        let text = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), true);
        index_sheet(&text)
    }

    /// The stored answer cell for a one-based sheet line.
    pub fn answer_for_line(&self, line: u32) -> Option<answers::AnswerCell> {
        self.answers.borrow().cells.get(&line).cloned()
    }

    /// Copy `text` to the system clipboard.
    pub fn copy_to_clipboard(&self, text: &str) {
        self.view.display().clipboard().set_text(text);
    }

    /// The insert-mark position as an iterator.
    fn cursor_iter(&self) -> gtk4::TextIter {
        let offset = self.buffer.cursor_position();
        let mut iter = self.buffer.start_iter();
        iter.set_offset(offset);
        iter
    }

    /// Place the cursor at a one-based line and scroll it into view.
    pub fn goto_line(&self, line: usize) {
        let mut iter = self.buffer.start_iter();
        iter.set_line(line.saturating_sub(1) as i32);
        self.buffer.place_cursor(&iter);
        self.view.scroll_to_iter(&mut iter, 0.0, false, 0.0, 0.0);
    }

    /// The identifier under (or ending at) the cursor, if any. The
    /// scan is the pure helper's (boundary conditions are slice
    /// scans, so a cursor on the sheet's first word cannot hang the
    /// backward walk the old TextIter loop hung on).
    pub fn word_at_cursor(&self) -> Option<String> {
        let ins = self.cursor_iter();
        let line = ins.line();
        let col = ins.line_offset() as usize;
        let line_start = self.buffer.iter_at_line(line)?;
        let mut line_end = line_start;
        line_end.forward_to_line_end();
        let raw = self.buffer.text(&line_start, &line_end, true).to_string();
        let word = crate::cursor::word_at_char_offset(&raw, col)?;
        Some(word.to_string())
    }

    /// Complete the word before the cursor from sheet names bound
    /// above it plus the engine's own names (units, constants,
    /// datetime vocabulary), NoteCalc's rule: act only on a unique
    /// match. Returns whether a completion was inserted.
    pub fn complete_variable(&self) -> bool {
        let ins = self.cursor_iter();
        let mut line_start = ins;
        line_start.set_line_offset(0);
        let before = self.buffer.text(&line_start, &ins, true).to_string();
        // the trailing identifier word, untrimmed: whitespace right
        // before the cursor means no prefix (the old trim_end()
        // inserted completions after the spaces instead)
        let Some(prefix) = crate::cursor::completion_prefix_before(&before) else {
            return false;
        };
        let cursor_line = ins.line() as usize + 1;
        let text = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), true);
        let names = quire_eval::completion_names(&text, cursor_line, prefix);
        if names.len() != 1 {
            return false;
        }
        let completion = &names[0][prefix.len()..];
        let mut at = ins;
        self.buffer.insert_interactive(&mut at, completion, true);
        true
    }

    /// Cycle the cursor line's answer format (Alt+Up/Down). This is
    /// view state only: the sheet stays clean, and the choice rides
    /// the line number until stable line ids land.
    fn cycle_line_format(&self, next: bool) {
        let line = self.cursor_iter().line() as u32 + 1;
        let format = {
            let mut formats = self.formats.borrow_mut();
            let current = formats
                .get(&line)
                .copied()
                .unwrap_or(answers::LineFormat::Standard);
            let next_format = if next {
                current.next()
            } else {
                current.previous()
            };
            formats.insert(line, next_format);
            next_format
        };
        let _ = format;
        self.refresh_answers();
    }

    /// Recompute the answers map (formats included) and repaint.
    pub(crate) fn refresh_answers(&self) {
        let text = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), true);
        self.evaluate_answers(&text);
        self.renderer.queue_draw();
    }

    fn evaluate_answers(&self, text: &str) -> (quire_eval::SheetStats, usize) {
        #[cfg(test)]
        self.evaluation_count.set(self.evaluation_count.get() + 1);
        let (evaluation, stats) = answers::compute_with_formats_stats(
            text,
            &self.formats.borrow(),
            crate::settings::answer_decimals(),
        );
        let cells = evaluation.cells.clone();
        let error_count = cells.values().filter(|cell| cell.is_error).count();
        self.answers.replace(evaluation);
        self.copy_expression.replace(None);
        self.apply_error_highlights(&cells);
        self.renderer.set_answers(cells);
        self.refresh_selection_sum();
        self.refresh_copy_expression();
        (stats, error_count)
    }

    /// The token-level error underline: each failed line's error span
    /// (the exact token that failed) gets a red underline in the
    /// sheet. Previous highlights are cleared every pass - the map is
    /// rebuilt wholesale, so the tags follow.
    fn apply_error_highlights(&self, cells: &std::collections::HashMap<u32, answers::AnswerCell>) {
        // unchanged error sets are common (most bursts edit one line);
        // skipping the teardown/rebuild keeps error lines from
        // repainting every pass
        let mut signature: Vec<(u32, usize, usize)> = cells
            .iter()
            .filter_map(|(num, cell)| cell.error_span.map(|(a, b)| (*num, a, b)))
            .collect();
        // HashMap iteration order varies across rebuilt maps; the
        // memo compares SEQUENCES, so an unsorted signature defeats
        // itself on multi-error sheets
        signature.sort_unstable();
        if *self.error_signature.borrow() == signature {
            return;
        }
        *self.error_signature.borrow_mut() = signature.clone();

        let tag_table = self.buffer.tag_table();
        if tag_table.lookup("quire-error-token").is_none() {
            let tag = gtk4::TextTag::new(Some("quire-error-token"));
            tag.set_underline(gtk4::pango::Underline::Single);
            tag.set_underline_rgba(Some(&gtk4::gdk::RGBA::new(0.769, 0.455, 0.431, 1.0)));
            tag_table.add(&tag);
        }
        let start = self.buffer.start_iter();
        let end = self.buffer.end_iter();
        self.buffer
            .remove_tag_by_name("quire-error-token", &start, &end);

        for (line_number, cell) in cells {
            let Some((char_start, char_end)) = cell.error_span else {
                continue;
            };
            let mut start = self.buffer.start_iter();
            start.set_line(*line_number as i32 - 1);
            start.forward_chars(char_start as i32);
            let mut end = self.buffer.start_iter();
            end.set_line(*line_number as i32 - 1);
            end.forward_chars(char_end as i32);
            self.buffer
                .apply_tag_by_name("quire-error-token", &start, &end);
        }
    }
}

fn read_sheet(file: &gio::File) -> Result<(String, BoundFile), String> {
    let (bytes, etag) = file
        .load_contents(gio::Cancellable::NONE)
        .map_err(|error| error.to_string())?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| "The file is not valid UTF-8.")?
        .to_owned();
    Ok((
        text,
        BoundFile {
            file: file.clone(),
            etag,
        },
    ))
}

/// Suppresses additional evaluation requests during the renumber
/// splices. The change from the user edit has already queued one.
struct RefSpliceGuard<'a> {
    page: &'a QuirePage,
}

impl<'a> RefSpliceGuard<'a> {
    fn new(page: &'a QuirePage) -> Option<Self> {
        {
            let borrowed = page.changed_handler.borrow();
            let handler = borrowed.as_ref()?;
            page.buffer.block_signal(handler);
        }
        Some(Self { page })
    }
}

impl Drop for RefSpliceGuard<'_> {
    fn drop(&mut self) {
        if let Some(handler) = self.page.changed_handler.borrow().as_ref() {
            self.page.buffer.unblock_signal(handler);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{QuirePage, WELCOME_SHEET, gio, glib};
    use gtk4::prelude::*;
    use std::cell::RefCell;
    use std::fs;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    #[gtk4::test]
    #[ignore = "requires a GTK display and an isolated GSettings profile"]
    fn document_open_reload_and_save_preserve_both_copies() {
        crate::settings::install();
        struct TempDir(PathBuf);
        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = TempDir(glib::mkdtemp(std::env::temp_dir().join("quire-doc-XXXXXX")).unwrap());
        let path = dir.0.join("sheet.quire");
        let invalid_path = dir.0.join("legacy.txt");
        let file = gio::File::for_path(&path);
        let invalid_file = gio::File::for_path(&invalid_path);
        let valid = "2 + 2 // café\n";
        let invalid = b"2 + 2 // caf\xe9\n";
        fs::write(&path, valid).unwrap();
        fs::write(&invalid_path, invalid).unwrap();

        let page = QuirePage::new();
        let buffer = page.buffer();
        let text = || buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
        page.open(&file).unwrap();
        assert!(page.open(&invalid_file).unwrap_err().contains("UTF-8"));
        assert!(page.file().unwrap().equal(&file));
        assert_eq!(text(), valid);
        assert_eq!(fs::read(&invalid_path).unwrap(), invalid);
        page.save_to(&file).unwrap();
        assert_eq!(fs::read(&path).unwrap(), valid.as_bytes());

        let reloads = Rc::new(RefCell::new(Vec::new()));
        let observed = reloads.clone();
        page.set_on_reload(move |result| observed.borrow_mut().push(result));
        let wait_for_reload = |success: bool| {
            let context = glib::MainContext::default();
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let mut results = reloads.borrow_mut();
                if let Some(index) = results.iter().position(|result| result.is_ok() == success) {
                    return results.remove(index);
                }
                drop(results);
                assert!(
                    Instant::now() < deadline,
                    "file monitor did not report a reload"
                );
                context.iteration(false);
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        fs::write(&path, invalid).unwrap();
        assert!(wait_for_reload(false).unwrap_err().contains("UTF-8"));
        assert_eq!(text(), valid);
        assert_eq!(fs::read(&path).unwrap(), invalid);
        assert!(page.file().unwrap().equal(&file));

        let external = "9 + 1 // external\n";
        fs::write(&path, external).unwrap();
        wait_for_reload(true).unwrap();
        assert_eq!(text(), external);
        buffer.insert(&mut buffer.end_iter(), "6 + 7\n");
        page.save_to(&file).unwrap();
        buffer.insert(&mut buffer.end_iter(), "8 + 9\n");
        page.save_to(&file).unwrap();
        assert!(!page.is_modified());

        buffer.insert(&mut buffer.end_iter(), "3 + 2\n");
        fs::write(&path, "40 + 2\n").unwrap();
        assert!(page.save_to(&file).unwrap_err().contains("Use Save As"));
        assert!(page.is_modified());
        assert_eq!(fs::read_to_string(&path).unwrap(), "40 + 2\n");
        let copy = dir.0.join("copy.quire");
        page.save_to(&gio::File::for_path(&copy)).unwrap();
        assert_eq!(fs::read_to_string(&copy).unwrap(), text().as_str());
        assert!(!page.is_modified());

        buffer.insert(&mut buffer.end_iter(), "5 + 6\n");
        fs::remove_file(&copy).unwrap();
        assert!(
            page.save_to(&gio::File::for_path(&copy))
                .unwrap_err()
                .contains("Use Save As")
        );
        assert!(!copy.exists());
        assert!(page.is_modified());
    }

    #[gtk4::test]
    #[ignore = "requires a GTK display and an isolated GSettings profile"]
    fn selection_sum_respects_line_boundaries_and_refreshes_after_edits() {
        crate::settings::install();
        let page = QuirePage::new();
        let sum = Rc::new(RefCell::new(None));
        page.set_on_selection_sum({
            let sum = sum.clone();
            move |value| {
                sum.replace(value);
            }
        });
        let buffer = page.buffer();
        page.load("2\n50\n100\n");
        let window = gtk4::Window::builder().child(&page.view).build();
        window.present();
        let first = buffer.start_iter();
        let second = buffer.iter_at_line(1).unwrap();
        let third = buffer.iter_at_line(2).unwrap();
        buffer.select_range(&second, &first);
        assert_eq!(sum.borrow().as_deref(), None);
        buffer.select_range(&first, &second);
        assert_eq!(sum.borrow().as_deref(), None);

        let mut within_second = second;
        within_second.forward_char();
        buffer.select_range(&first, &within_second);
        assert_eq!(sum.borrow().as_deref(), Some("52"));
        buffer.select_range(&third, &first);
        assert_eq!(sum.borrow().as_deref(), Some("52"));

        let evaluations = page.evaluation_count.get();
        for _ in 0..5 {
            buffer.select_range(&first, &second);
            assert_eq!(sum.borrow().as_deref(), None);
            buffer.select_range(&third, &first);
            assert_eq!(sum.borrow().as_deref(), Some("52"));
        }
        assert_eq!(page.evaluation_count.get(), evaluations);

        let mut within_first = first;
        within_first.forward_char();
        buffer.insert(&mut within_first, "0");
        let context = glib::MainContext::default();
        let deadline = Instant::now() + Duration::from_secs(5);
        while sum.borrow().as_deref() != Some("70") {
            assert!(Instant::now() < deadline, "last sum: {:?}", sum.borrow());
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(page.answer_for_line(1).unwrap().text, "20");
        assert_eq!(page.evaluation_count.get(), evaluations + 1);

        page.load("2 kg\n500 g\n100 m\n");
        let first = buffer.start_iter();
        let third = buffer.iter_at_line(2).unwrap();
        buffer.select_range(&first, &third);
        assert_eq!(sum.borrow().as_deref(), Some("2500 g"));
        buffer.select_range(&first, &buffer.end_iter());
        assert_eq!(sum.borrow().as_deref(), None);
        window.close();
    }

    #[gtk4::test]
    #[ignore = "requires a GTK display and an isolated clipboard"]
    fn editor_copy_expression_puts_source_on_the_clipboard() {
        crate::settings::install();
        let page = QuirePage::new();
        page.load("2400\n1 / 3\n3 m / (2 s)^2\n1 / 0\ntoday\n");
        let window = gtk4::Window::builder().child(&page.view).build();
        window.present();
        let buffer = page.buffer();
        let clipboard = page.view.display().clipboard();
        let copied = Rc::new(RefCell::new(None));

        for (line, expression) in [
            (0, "2400"),
            (1, "0.3333333333333333"),
            (2, "0.75 * (m * s^(-2))"),
        ] {
            buffer.place_cursor(&buffer.iter_at_line(line).unwrap());
            assert!(page.copy_expression_action.is_enabled());
            page.view
                .activate_action("quire.copy-expression", None)
                .unwrap();
            clipboard.read_text_async(gio::Cancellable::NONE, {
                let copied = copied.clone();
                move |result| {
                    copied.replace(result.unwrap());
                }
            });
            let context = glib::MainContext::default();
            let deadline = Instant::now() + Duration::from_secs(5);
            while copied.borrow().is_none() {
                assert!(Instant::now() < deadline, "clipboard did not return text");
                context.iteration(false);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(copied.take().as_deref(), Some(expression));
        }

        for line in [3, 4] {
            buffer.place_cursor(&buffer.iter_at_line(line).unwrap());
            assert!(!page.copy_expression_action.is_enabled());
        }
        buffer.select_range(&buffer.start_iter(), &buffer.iter_at_line(1).unwrap());
        assert!(!page.copy_expression_action.is_enabled());
        assert_eq!(page.answer_for_line(1).unwrap().text.trim_end(), "2,400");
        window.close();
    }

    #[gtk4::test]
    #[ignore = "requires a GTK display and an isolated GSettings profile"]
    fn editor_undo_and_redo_include_automatic_reference_renumbering() {
        crate::settings::install();
        let page = QuirePage::new();
        let buffer = page.buffer();
        assert!(crate::settings::follow_refs());
        let initial = "// Comments can move too\n3\n4\n&2\n";
        page.load(initial);
        let window = gtk4::Window::builder().child(&page.view).build();
        window.present();
        let text = || buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
        let insert = |at: gtk4::TextIter, text: &str| {
            buffer.place_cursor(&at);
            page.view.emit_by_name::<()>("insert-at-cursor", &[&text]);
        };
        let wait_for = |expected: &str| {
            let context = glib::MainContext::default();
            let deadline = Instant::now() + Duration::from_secs(5);
            while text() != expected {
                assert!(
                    Instant::now() < deadline,
                    "expected {expected:?}, got {:?}",
                    text()
                );
                context.iteration(false);
                std::thread::sleep(Duration::from_millis(5));
            }
        };

        insert(buffer.end_iter(), "7\n");
        let after_first_edit = "// Comments can move too\n3\n4\n&2\n7\n";
        assert_eq!(text(), after_first_edit);
        insert(buffer.start_iter(), "\n");
        let renumbered = "\n// Comments can move too\n3\n4\n&3\n7\n";
        wait_for(renumbered);
        assert!(buffer.can_undo(), "renumbering must keep the undo history");

        buffer.undo();
        assert_eq!(text(), after_first_edit);
        assert!(buffer.can_undo());
        buffer.redo();
        assert_eq!(text(), renumbered);
        buffer.undo();
        buffer.undo();
        assert_eq!(text(), initial);
        buffer.redo();
        buffer.redo();
        assert_eq!(text(), renumbered);

        insert(buffer.iter_at_line(2).unwrap(), "\n");
        wait_for("\n// Comments can move too\n\n3\n4\n&4\n7\n");
        assert!(buffer.can_undo());
        window.close();
    }

    /// The tour must evaluate clean: an error cell on the starter
    /// page is a broken first impression, and a silent regression in
    /// the engine would land exactly here.

    #[test]
    fn welcome_sheet_has_no_error_cells() {
        for (line, cell) in crate::answers::compute(WELCOME_SHEET) {
            assert!(!cell.is_error, "line {line}: {}", cell.text);
        }
    }

    #[test]
    fn welcome_sheet_carries_the_tour() {
        let cells = crate::answers::compute(WELCOME_SHEET);
        let texts: Vec<&str> = cells.values().map(|c| c.text.as_str()).collect();
        for expected in [
            // the percents region has one decimal (0.15), so its
            // integers pad to the shared dot column
            "230   ",
            "216   ",
            "12   ",
            "24   ",
            "42",
            "36",
            "200   ",
            "0.15",
            "0.101 g",
            "1,967.15135729",
            "460",
            "400",
            "200",
            // 2pi brings a five-fraction region
            "27      ",
            "1,420",
            "1,270",
            "150",
            "950 /month",
            "60 /quarter",
            "11400",
            "5300 g",
            "150 min",
            "3,540",
        ] {
            assert!(
                texts.contains(&expected),
                "the tour lost its {expected} line: {texts:?}"
            );
        }
    }
}
