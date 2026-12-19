// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! The window: drop files, pick a goal, convert; a queue with every command
//! shown. Phosphor Modern look (see theme.rs).

use crate::theme::{Look, Themer};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use phosphor_convert::bus::{self, Handler, Proposal};
use phosphor_convert::engines::{h264_notice, install_command, Distro, EngineId, Engines};
use phosphor_convert::goals::{Goal, OptionKind, Options, CLIP_LENGTHS, MAX_EDGES, TARGET_SIZES};
use phosphor_convert::media::{self, FileInfo, Kind};
use phosphor_convert::plan::{self, Ctx, Paper, Plan};
use phosphor_convert::runner::{self, Event};
use phosphor_convert::settings::Settings;
use phosphor_convert::{APP_ID, VERSION};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const REPO: &str = "https://github.com/The-Cate-Tech/phosphor-convert";

pub fn run(files: Vec<PathBuf>, bus_flag: bool) -> std::process::ExitCode {
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    let state: Rc<RefCell<Option<Rc<App>>>> = Rc::new(RefCell::new(None));

    let st = state.clone();
    app.connect_activate(move |a| {
        let w = ensure_window(a, &st, bus_flag);
        w.window.present();
    });
    let st = state.clone();
    app.connect_open(move |a, files, _| {
        let w = ensure_window(a, &st, bus_flag);
        w.window.present();
        let paths: Vec<PathBuf> = files.iter().filter_map(|f| f.path()).collect();
        w.add_files(paths);
    });
    app.connect_shutdown(|_| bus::stop());
    app.set_accels_for_action("win.add-files", &["<Ctrl>o"]);
    app.set_accels_for_action("app.quit", &["<Ctrl>q"]);
    let quit = gio::SimpleAction::new("quit", None);
    let a2 = app.clone();
    quit.connect_activate(move |_, _| a2.quit());
    app.add_action(&quit);

    let mut argv = vec!["phosphor-convert".to_string()];
    argv.extend(files.iter().map(|p| p.to_string_lossy().into_owned()));
    let code = app.run_with_args(&argv);
    if code == glib::ExitCode::SUCCESS { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE }
}

fn ensure_window(app: &adw::Application, st: &Rc<RefCell<Option<Rc<App>>>>, bus_flag: bool) -> Rc<App> {
    if let Some(w) = st.borrow().as_ref() {
        return w.clone();
    }
    let w = App::build(app, bus_flag);
    *st.borrow_mut() = Some(w.clone());
    w
}

// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum JobState {
    Proposed(Option<String>),
    Waiting,
    Running,
    Done(PathBuf),
    Failed(String),
    Cancelled,
}

impl JobState {
    fn word(&self) -> &'static str {
        match self {
            JobState::Proposed(_) => "Proposed",
            JobState::Waiting => "Waiting",
            JobState::Running => "Converting",
            JobState::Done(_) => "Done",
            JobState::Failed(_) => "Failed",
            JobState::Cancelled => "Cancelled",
        }
    }
}

struct JobWidgets {
    row: gtk::ListBoxRow,
    state: gtk::Label,
    step: gtk::Label,
    bar: gtk::ProgressBar,
    notes: gtk::Label,
    error: gtk::Label,
    commands: gtk::Label,
    expander: gtk::Expander,
    start: gtk::Button,
    dismiss: gtk::Button,
    cancel: gtk::Button,
    show: gtk::Button,
    open: gtk::Button,
}

struct Job {
    id: u64,
    file: FileInfo,
    goal: Goal,
    opts: Options,
    out_dir: PathBuf,
    state: JobState,
    plan: Option<Plan>,
    cancel: Arc<AtomicBool>,
    w: JobWidgets,
}

struct BusHandler {
    engines: Arc<Mutex<Arc<Engines>>>,
    ids: Arc<AtomicU64>,
    tx: async_channel::Sender<(u64, Proposal)>,
    status: Arc<Mutex<Vec<serde_json::Value>>>,
    enabled: Arc<AtomicBool>,
}

impl Handler for BusHandler {
    fn inspect(&self, path: &Path) -> FileInfo {
        let e = self.engines.lock().unwrap().clone();
        media::inspect(path, &e)
    }
    fn propose(&self, p: Proposal) -> Result<u64, String> {
        if !self.enabled.load(Ordering::SeqCst) {
            return Err("the Phosphor bus is turned off".into());
        }
        let id = self.ids.fetch_add(1, Ordering::SeqCst);
        self.tx.send_blocking((id, p)).map_err(|_| "Phosphor Convert is closing".to_string())?;
        Ok(id)
    }
    fn queue_status(&self) -> serde_json::Value {
        serde_json::Value::Array(self.status.lock().unwrap().clone())
    }
}

struct App {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    stack: adw::ViewStack,
    queue_page: adw::ViewStackPage,
    themer: Themer,
    distro: Distro,
    engines: RefCell<Arc<Engines>>,
    engines_shared: Arc<Mutex<Arc<Engines>>>,
    engines_ready: Cell<bool>,
    settings: RefCell<Settings>,
    paper: Paper,
    self_exe: String,

    files: RefCell<Vec<FileInfo>>,
    goal: Cell<Option<Goal>>,
    opts: RefCell<Options>,

    jobs: RefCell<Vec<Job>>,
    ids: Arc<AtomicU64>,
    running: Cell<Option<u64>>,
    events: async_channel::Sender<(u64, Event)>,
    status_shared: Arc<Mutex<Vec<serde_json::Value>>>,
    bus_enabled: Arc<AtomicBool>,
    bus_started: Cell<bool>,
    bus_handler: Arc<BusHandler>,

    // Convert page
    drop_card: gtk::Box,
    files_group: adw::PreferencesGroup,
    file_rows: RefCell<Vec<adw::ActionRow>>,
    goals_group: adw::PreferencesGroup,
    goal_buttons: Vec<(Goal, gtk::Button)>,
    no_goal: gtk::Label,
    options_group: adw::PreferencesGroup,
    row_target: adw::ComboRow,
    row_edge: adw::ComboRow,
    row_start: adw::SpinRow,
    row_len: adw::ComboRow,
    row_strip: adw::SwitchRow,
    save_group: adw::PreferencesGroup,
    row_save: adw::ComboRow,
    row_folder: adw::ActionRow,
    adv_format: gtk::Label,
    adv_notes: gtk::Label,
    adv_commands: gtk::Label,
    status: gtk::Label,
    status_engines: gtk::Button,
    convert: gtk::Button,
    // Queue page
    queue_list: gtk::ListBox,
    queue_empty: adw::StatusPage,
    queue_clear: gtk::Button,
}

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    for c in classes {
        l.add_css_class(c);
    }
    l
}

fn string_list(items: &[&str]) -> gtk::StringList {
    gtk::StringList::new(items)
}

impl App {
    fn build(app: &adw::Application, bus_flag: bool) -> Rc<App> {
        gtk::Window::set_default_icon_name(APP_ID);
        let settings = Settings::load();
        let themer = Themer::install();
        themer.apply(Look::from_id(&settings.look));

        let (tx, rx) = async_channel::unbounded::<(u64, Event)>();
        let (ptx, prx) = async_channel::unbounded::<(u64, Proposal)>();
        let ids = Arc::new(AtomicU64::new(1));
        let engines = Arc::new(Engines::default());
        let engines_shared = Arc::new(Mutex::new(engines.clone()));
        let status_shared = Arc::new(Mutex::new(Vec::new()));
        let bus_enabled = Arc::new(AtomicBool::new(settings.bus_enabled || bus_flag));
        let bus_handler = Arc::new(BusHandler {
            engines: engines_shared.clone(),
            ids: ids.clone(),
            tx: ptx,
            status: status_shared.clone(),
            enabled: bus_enabled.clone(),
        });

        // ---- Convert page -------------------------------------------------
        let page = gtk::Box::new(gtk::Orientation::Vertical, 18);
        page.set_margin_top(18);
        page.set_margin_bottom(24);
        page.set_margin_start(12);
        page.set_margin_end(12);

        let drop_card = gtk::Box::new(gtk::Orientation::Vertical, 10);
        drop_card.add_css_class("pc-drop");
        let icon = gtk::Image::from_icon_name(APP_ID);
        icon.set_pixel_size(112);
        drop_card.append(&icon);
        let t = gtk::Label::new(Some("Drop files here"));
        t.add_css_class("pc-drop-title");
        drop_card.append(&t);
        let sub = gtk::Label::new(Some("Video, audio, pictures, iPhone photos, documents and Markdown.\nNothing leaves this computer."));
        sub.set_justify(gtk::Justification::Center);
        sub.add_css_class("dim-label");
        drop_card.append(&sub);
        let choose = gtk::Button::with_label("Choose files…");
        choose.add_css_class("pill");
        choose.add_css_class("suggested-action");
        choose.set_halign(gtk::Align::Center);
        choose.set_margin_top(8);
        choose.set_action_name(Some("win.add-files"));
        drop_card.append(&choose);
        page.append(&drop_card);

        let files_group = adw::PreferencesGroup::builder().title("Files").build();
        let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let add_btn = gtk::Button::from_icon_name("list-add-symbolic");
        add_btn.set_tooltip_text(Some("Add files (Ctrl+O)"));
        add_btn.add_css_class("flat");
        add_btn.set_action_name(Some("win.add-files"));
        let clear_btn = gtk::Button::with_label("Clear");
        clear_btn.add_css_class("flat");
        hdr.append(&add_btn);
        hdr.append(&clear_btn);
        files_group.set_header_suffix(Some(&hdr));
        files_group.set_visible(false);
        page.append(&files_group);

        let goals_group = adw::PreferencesGroup::builder().title("What do you want?").build();
        let flow = gtk::FlowBox::new();
        flow.set_selection_mode(gtk::SelectionMode::None);
        flow.set_homogeneous(true);
        flow.set_max_children_per_line(2);
        flow.set_min_children_per_line(1);
        flow.set_row_spacing(10);
        flow.set_column_spacing(10);
        let mut goal_buttons = Vec::new();
        for g in Goal::ALL {
            let b = gtk::Button::new();
            b.add_css_class("flat");
            b.add_css_class("pc-goal");
            let v = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let t = label(g.title(), &["pc-goal-title"]);
            let s = label(g.subtitle(), &["dim-label", "caption"]);
            v.append(&t);
            v.append(&s);
            b.set_child(Some(&v));
            flow.append(&b);
            goal_buttons.push((g, b));
        }
        goals_group.add(&flow);
        let no_goal = label("These files don't share a goal. Convert them in separate batches.", &["dim-label"]);
        no_goal.set_visible(false);
        goals_group.add(&no_goal);
        goals_group.set_visible(false);
        page.append(&goals_group);

        let options_group = adw::PreferencesGroup::builder().title("Options").build();
        let row_target = adw::ComboRow::builder()
            .title("Size limit")
            .subtitle("The finished file will be under this")
            .model(&string_list(&TARGET_SIZES.map(|t| t.1)))
            .selected(1)
            .build();
        let row_edge = adw::ComboRow::builder()
            .title("Longest edge")
            .subtitle("Bigger pictures are shrunk; smaller ones are left alone")
            .model(&string_list(&MAX_EDGES.map(|t| t.1)))
            .selected(1)
            .build();
        let row_start = adw::SpinRow::with_range(0.0, 86_400.0, 0.5);
        row_start.set_title("Start at");
        row_start.set_subtitle("Seconds from the beginning");
        row_start.set_digits(1);
        let row_len = adw::ComboRow::builder()
            .title("Length")
            .model(&string_list(&CLIP_LENGTHS.map(|t| t.1)))
            .selected(1)
            .build();
        let row_strip = adw::SwitchRow::builder()
            .title("Remove location and camera data")
            .subtitle("GPS position, camera model, editing software and other hidden data")
            .active(true)
            .build();
        for r in [row_target.upcast_ref::<gtk::Widget>(), row_edge.upcast_ref(), row_start.upcast_ref(), row_len.upcast_ref(), row_strip.upcast_ref()] {
            options_group.add(r);
        }
        let adv = adw::ExpanderRow::builder().title("Advanced").subtitle("Exact formats and the commands that will run").build();
        let adv_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
        adv_box.set_margin_top(10);
        adv_box.set_margin_bottom(12);
        adv_box.set_margin_start(12);
        adv_box.set_margin_end(12);
        let adv_format = label("", &[]);
        let adv_notes = label("", &["pc-green", "caption"]);
        let adv_commands = label("", &["pc-mono"]);
        adv_commands.set_selectable(true);
        adv_box.append(&adv_format);
        adv_box.append(&adv_notes);
        adv_box.append(&adv_commands);
        let adv_row = gtk::ListBoxRow::new();
        adv_row.set_activatable(false);
        adv_row.set_child(Some(&adv_box));
        adv.add_row(&adv_row);
        options_group.add(&adv);
        options_group.set_visible(false);
        page.append(&options_group);

        let save_group = adw::PreferencesGroup::new();
        let row_save = adw::ComboRow::builder()
            .title("Save to")
            .model(&string_list(&["Next to the original", "A folder I choose"]))
            .build();
        let row_folder = adw::ActionRow::builder().title("Folder").build();
        row_folder.set_use_markup(false);
        let change = gtk::Button::with_label("Change…");
        change.set_valign(gtk::Align::Center);
        row_folder.add_suffix(&change);
        save_group.add(&row_save);
        save_group.add(&row_folder);
        save_group.set_visible(false);
        page.append(&save_group);

        let status_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let status = label("", &["warning"]);
        status.set_hexpand(true);
        let status_engines = gtk::Button::with_label("Engines…");
        status_engines.set_action_name(Some("app.engines"));
        status_engines.set_valign(gtk::Align::Center);
        status_engines.set_visible(false);
        status_box.append(&status);
        status_box.append(&status_engines);
        page.append(&status_box);

        let convert = gtk::Button::with_label("Convert");
        convert.add_css_class("pill");
        convert.add_css_class("suggested-action");
        convert.set_halign(gtk::Align::Center);
        convert.set_visible(false);
        page.append(&convert);

        let clamp = adw::Clamp::builder().maximum_size(760).child(&page).build();
        let convert_scroll = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&clamp).build();

        // ---- Queue page ---------------------------------------------------
        let qbox = gtk::Box::new(gtk::Orientation::Vertical, 12);
        qbox.set_margin_top(18);
        qbox.set_margin_bottom(24);
        qbox.set_margin_start(12);
        qbox.set_margin_end(12);
        let queue_empty = adw::StatusPage::builder()
            .icon_name("folder-download-symbolic")
            .title("Nothing in the queue")
            .description("Conversions show up here, with the exact commands they run.")
            .build();
        queue_empty.set_vexpand(true);
        let queue_list = gtk::ListBox::new();
        queue_list.add_css_class("boxed-list");
        queue_list.set_selection_mode(gtk::SelectionMode::None);
        queue_list.set_visible(false);
        let queue_clear = gtk::Button::with_label("Clear finished");
        queue_clear.add_css_class("flat");
        queue_clear.set_halign(gtk::Align::End);
        queue_clear.set_visible(false);
        qbox.append(&queue_clear);
        qbox.append(&queue_list);
        qbox.append(&queue_empty);
        let qclamp = adw::Clamp::builder().maximum_size(760).child(&qbox).build();
        let queue_scroll = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&qclamp).build();

        let stack = adw::ViewStack::new();
        stack.add_titled_with_icon(&convert_scroll, Some("convert"), "Convert", "document-open-symbolic");
        let queue_page = stack.add_titled_with_icon(&queue_scroll, Some("queue"), "Queue", "view-list-symbolic");

        let header = adw::HeaderBar::new();
        let switcher = adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Wide).build();
        header.set_title_widget(Some(&switcher));
        let menu = gio::Menu::new();
        menu.append(Some("Engines"), Some("app.engines"));
        menu.append(Some("Preferences"), Some("app.preferences"));
        menu.append(Some("About Phosphor Convert"), Some("app.about"));
        let menu_btn = gtk::MenuButton::builder().icon_name("open-menu-symbolic").menu_model(&menu).tooltip_text("Menu").build();
        header.pack_end(&menu_btn);

        let tv = adw::ToolbarView::new();
        tv.add_top_bar(&header);
        tv.set_content(Some(&stack));
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&tv));

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Phosphor Convert")
            .default_width(760)
            .default_height(860)
            .content(&toasts)
            .build();

        let self_exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "phosphor-convert".into());

        let me = Rc::new(App {
            window,
            toasts,
            stack,
            queue_page,
            themer,
            distro: Distro::detect(),
            engines: RefCell::new(engines),
            engines_shared,
            engines_ready: Cell::new(false),
            settings: RefCell::new(settings),
            paper: Paper::from_env(),
            self_exe,
            files: RefCell::new(Vec::new()),
            goal: Cell::new(None),
            opts: RefCell::new(Options::defaults_for(Goal::Small)),
            jobs: RefCell::new(Vec::new()),
            ids,
            running: Cell::new(None),
            events: tx,
            status_shared,
            bus_enabled,
            bus_started: Cell::new(false),
            bus_handler,
            drop_card,
            files_group,
            file_rows: RefCell::new(Vec::new()),
            goals_group,
            goal_buttons,
            no_goal,
            options_group,
            row_target,
            row_edge,
            row_start,
            row_len,
            row_strip,
            save_group,
            row_save,
            row_folder,
            adv_format,
            adv_notes,
            adv_commands,
            status,
            status_engines,
            convert,
            queue_list,
            queue_empty,
            queue_clear,
        });

        me.wire(app, &clear_btn, &change, rx, prx);
        me.load_save_settings();
        me.detect_engines(false);
        if me.bus_enabled.load(Ordering::SeqCst) {
            me.start_bus();
        }
        me
    }

    fn wire(
        self: &Rc<Self>,
        app: &adw::Application,
        clear_btn: &gtk::Button,
        change: &gtk::Button,
        rx: async_channel::Receiver<(u64, Event)>,
        prx: async_channel::Receiver<(u64, Proposal)>,
    ) {
        // Actions
        let add = gio::SimpleAction::new("add-files", None);
        let me = self.clone();
        add.connect_activate(move |_, _| me.choose_files());
        self.window.add_action(&add);

        let me = self.clone();
        let a = gio::SimpleAction::new("engines", None);
        a.connect_activate(move |_, _| me.show_engines());
        app.add_action(&a);
        let me = self.clone();
        let a = gio::SimpleAction::new("preferences", None);
        a.connect_activate(move |_, _| me.show_preferences());
        app.add_action(&a);
        let me = self.clone();
        let a = gio::SimpleAction::new("about", None);
        a.connect_activate(move |_, _| me.show_about());
        app.add_action(&a);

        let me = self.clone();
        clear_btn.connect_clicked(move |_| {
            me.files.borrow_mut().clear();
            me.refresh();
        });

        // Drag and drop anywhere in the window.
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let me = self.clone();
        drop.connect_drop(move |_, value, _, _| {
            me.drop_card.remove_css_class("pc-hover");
            if let Ok(list) = value.get::<gdk::FileList>() {
                let paths: Vec<PathBuf> = list.files().iter().filter_map(|f| f.path()).collect();
                me.stack.set_visible_child_name("convert");
                me.add_files(paths);
                return true;
            }
            false
        });
        let me = self.clone();
        drop.connect_enter(move |_, _, _| {
            me.drop_card.add_css_class("pc-hover");
            gdk::DragAction::COPY
        });
        let me = self.clone();
        drop.connect_leave(move |_| me.drop_card.remove_css_class("pc-hover"));
        self.window.add_controller(drop);

        // Goals
        for (g, b) in &self.goal_buttons {
            let me = self.clone();
            let g = *g;
            b.connect_clicked(move |_| me.select_goal(g));
        }

        // Options
        let me = self.clone();
        self.row_target.connect_selected_notify(move |r| {
            me.opts.borrow_mut().target_mb = TARGET_SIZES.get(r.selected() as usize).map(|t| t.0).unwrap_or(10);
            me.update_preview();
        });
        let me = self.clone();
        self.row_edge.connect_selected_notify(move |r| {
            me.opts.borrow_mut().max_edge = MAX_EDGES.get(r.selected() as usize).map(|t| t.0).unwrap_or(1920);
            me.update_preview();
        });
        let me = self.clone();
        self.row_start.connect_value_notify(move |r| {
            me.opts.borrow_mut().clip_start = r.value();
            me.update_preview();
        });
        let me = self.clone();
        self.row_len.connect_selected_notify(move |r| {
            me.opts.borrow_mut().clip_len = CLIP_LENGTHS.get(r.selected() as usize).map(|t| t.0).unwrap_or(10.0);
            me.update_preview();
        });
        let me = self.clone();
        self.row_strip.connect_active_notify(move |r| {
            me.opts.borrow_mut().strip = r.is_active();
            me.update_preview();
        });

        // Save location
        let me = self.clone();
        self.row_save.connect_selected_notify(move |r| {
            if r.selected() == 1 && me.settings.borrow().save_folder.is_none() {
                me.choose_folder();
            } else if r.selected() == 0 {
                me.settings.borrow_mut().save_folder = None;
                let _ = me.settings.borrow().save();
            }
            me.load_save_settings();
            me.update_preview();
        });
        let me = self.clone();
        change.connect_clicked(move |_| me.choose_folder());

        let me = self.clone();
        self.convert.connect_clicked(move |_| me.enqueue_selection());

        let me = self.clone();
        self.queue_clear.connect_clicked(move |_| me.clear_finished());
        let me = self.clone();
        self.stack.connect_visible_child_name_notify(move |s| {
            if s.visible_child_name().as_deref() == Some("queue") {
                me.queue_page.set_needs_attention(false);
            }
        });

        // Runner events
        let me = self.clone();
        glib::spawn_future_local(async move {
            while let Ok((id, ev)) = rx.recv().await {
                me.on_event(id, ev);
            }
        });
        // Bus proposals
        let me = self.clone();
        glib::spawn_future_local(async move {
            while let Ok((id, p)) = prx.recv().await {
                me.add_proposal(id, p);
            }
        });
    }

    // ---- Engines ----------------------------------------------------------

    fn detect_engines(self: &Rc<Self>, then_show: bool) {
        self.engines_ready.set(false);
        self.refresh();
        let me = self.clone();
        glib::spawn_future_local(async move {
            let e = gio::spawn_blocking(Engines::detect).await.unwrap_or_default();
            let e = Arc::new(e);
            *me.engines_shared.lock().unwrap() = e.clone();
            *me.engines.borrow_mut() = e;
            me.engines_ready.set(true);
            // Re-probe files added before detection finished (no durations yet).
            let paths: Vec<PathBuf> = me.files.borrow().iter().map(|f| PathBuf::from(&f.path)).collect();
            if !paths.is_empty() {
                me.files.borrow_mut().clear();
                me.add_files(paths);
            }
            me.refresh();
            if then_show {
                me.show_engines();
            }
        });
    }

    // ---- Files ------------------------------------------------------------

    fn choose_files(self: &Rc<Self>) {
        let dlg = gtk::FileDialog::builder().title("Choose files to convert").modal(true).build();
        let me = self.clone();
        dlg.open_multiple(Some(&self.window), None::<&gio::Cancellable>, move |res| {
            if let Ok(model) = res {
                let mut paths = Vec::new();
                for i in 0..model.n_items() {
                    if let Some(f) = model.item(i).and_then(|o| o.downcast::<gio::File>().ok()) {
                        if let Some(p) = f.path() {
                            paths.push(p);
                        }
                    }
                }
                me.stack.set_visible_child_name("convert");
                me.add_files(paths);
            }
        });
    }

    fn add_files(self: &Rc<Self>, paths: Vec<PathBuf>) {
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .filter(|p| p.is_file())
            .filter(|p| !self.files.borrow().iter().any(|f| Path::new(&f.path) == p))
            .collect();
        if paths.is_empty() {
            return;
        }
        let engines = self.engines.borrow().clone();
        let me = self.clone();
        glib::spawn_future_local(async move {
            let infos = gio::spawn_blocking(move || paths.iter().map(|p| media::inspect(p, &engines)).collect::<Vec<_>>())
                .await
                .unwrap_or_default();
            me.files.borrow_mut().extend(infos);
            // A goal that no longer fits is dropped; a single fitting goal is picked.
            me.refresh();
        });
    }

    fn remove_file(self: &Rc<Self>, path: &str) {
        self.files.borrow_mut().retain(|f| f.path != path);
        self.refresh();
    }

    fn common_goals(&self) -> Vec<Goal> {
        let files = self.files.borrow();
        Goal::ALL.into_iter().filter(|g| !files.is_empty() && files.iter().all(|f| g.accepts_kind(f.kind))).collect()
    }

    fn refresh(self: &Rc<Self>) {
        let has_files = !self.files.borrow().is_empty();
        self.drop_card.set_visible(!has_files);
        self.files_group.set_visible(has_files);
        for r in self.file_rows.borrow_mut().drain(..) {
            self.files_group.remove(&r);
        }
        for f in self.files.borrow().iter() {
            let name = Path::new(&f.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let row = adw::ActionRow::builder().title(&name).subtitle(f.summary()).build();
            row.set_use_markup(false);
            row.set_title_lines(1);
            let rm = gtk::Button::from_icon_name("window-close-symbolic");
            rm.add_css_class("flat");
            rm.set_valign(gtk::Align::Center);
            rm.set_tooltip_text(Some("Remove from the list"));
            let me = self.clone();
            let p = f.path.clone();
            rm.connect_clicked(move |_| me.remove_file(&p));
            row.add_suffix(&rm);
            self.files_group.add(&row);
            self.file_rows.borrow_mut().push(row);
        }
        let n = self.files.borrow().len();
        self.files_group.set_title(if n == 1 { "1 file" } else { "Files" });
        if n > 1 {
            self.files_group.set_title(&format!("{n} files"));
        }

        let goals = self.common_goals();
        self.goals_group.set_visible(has_files);
        for (g, b) in &self.goal_buttons {
            if let Some(child) = b.parent() {
                child.set_visible(goals.contains(g));
            }
        }
        self.no_goal.set_visible(has_files && goals.is_empty());
        if let Some(g) = self.goal.get() {
            if !goals.contains(&g) {
                self.goal.set(None);
            }
        }
        if self.goal.get().is_none() && goals.len() == 1 {
            self.goal.set(Some(goals[0]));
            self.apply_goal_defaults(goals[0]);
        }
        for (g, b) in &self.goal_buttons {
            if Some(*g) == self.goal.get() {
                b.add_css_class("pc-selected");
            } else {
                b.remove_css_class("pc-selected");
            }
        }
        let show_opts = has_files && self.goal.get().is_some();
        self.options_group.set_visible(show_opts);
        self.save_group.set_visible(show_opts);
        if let Some(g) = self.goal.get() {
            let o = g.options();
            self.row_target.set_visible(o.contains(&OptionKind::TargetSize));
            self.row_edge.set_visible(o.contains(&OptionKind::MaxEdge));
            self.row_start.set_visible(o.contains(&OptionKind::ClipRange));
            self.row_len.set_visible(o.contains(&OptionKind::ClipRange));
            self.row_strip.set_visible(o.contains(&OptionKind::Strip));
        }
        self.update_preview();
    }

    fn select_goal(self: &Rc<Self>, g: Goal) {
        self.goal.set(Some(g));
        self.apply_goal_defaults(g);
        self.refresh();
    }

    fn apply_goal_defaults(&self, g: Goal) {
        let mut o = self.opts.borrow_mut();
        o.strip = g.default_strip();
        drop(o);
        self.row_strip.set_active(g.default_strip());
        let mut o = self.opts.borrow_mut();
        o.target_mb = TARGET_SIZES.get(self.row_target.selected() as usize).map(|t| t.0).unwrap_or(10);
        o.max_edge = MAX_EDGES.get(self.row_edge.selected() as usize).map(|t| t.0).unwrap_or(1920);
        o.clip_start = self.row_start.value();
        o.clip_len = CLIP_LENGTHS.get(self.row_len.selected() as usize).map(|t| t.0).unwrap_or(10.0);
    }

    fn out_dir_for(&self, f: &FileInfo) -> PathBuf {
        match &self.settings.borrow().save_folder {
            Some(d) => PathBuf::from(d),
            None => Path::new(&f.path).parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")),
        }
    }

    fn plan_for(&self, f: &FileInfo, g: Goal, o: &Options, out_dir: &Path, work: &Path) -> Result<Plan, plan::PlanError> {
        let e = self.engines.borrow().clone();
        let ctx = Ctx { engines: &e, out_dir, work_dir: work, self_exe: &self.self_exe, paper: self.paper };
        plan::plan(g, f, o, &ctx)
    }

    fn update_preview(self: &Rc<Self>) {
        let files = self.files.borrow();
        let Some(g) = self.goal.get() else {
            self.convert.set_visible(false);
            self.status.set_text(if files.is_empty() || self.engines_ready.get() { "" } else { "Checking which engines are installed…" });
            self.status_engines.set_visible(false);
            return;
        };
        if files.is_empty() {
            self.convert.set_visible(false);
            return;
        }
        self.adv_format.set_text(g.format_note());
        let o = self.opts.borrow().clone();
        if !self.engines_ready.get() {
            self.status.set_text("Checking which engines are installed…");
            self.convert.set_visible(false);
            return;
        }
        let mut first_err = None;
        let mut preview = String::new();
        let mut notes = Vec::new();
        for (i, f) in files.iter().enumerate() {
            let out_dir = self.out_dir_for(f);
            let work = out_dir.join(".phosphor-convert-preview");
            match self.plan_for(f, g, &o, &out_dir, &work) {
                Ok(p) => {
                    if i == 0 {
                        preview = display_commands(&p);
                        notes = p.notes.clone();
                    }
                }
                Err(e) => {
                    if first_err.is_none() {
                        let name = Path::new(&f.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        first_err = Some((name, e));
                    }
                }
            }
        }
        self.adv_commands.set_text(if preview.is_empty() { "—" } else { &preview });
        self.adv_notes.set_text(&notes.join("\n"));
        self.adv_notes.set_visible(!notes.is_empty());
        match first_err {
            Some((name, e)) => {
                let msg = if files.len() > 1 { format!("{name}: {e}") } else { e.to_string() };
                self.status.set_text(&msg);
                let engine_problem = matches!(e, plan::PlanError::MissingEngine { .. } | plan::PlanError::NoH264 | plan::PlanError::NoAudioEncoder { .. });
                self.status_engines.set_visible(engine_problem);
                self.convert.set_visible(false);
            }
            None => {
                self.status.set_text("");
                self.status_engines.set_visible(false);
                self.convert.set_visible(true);
                let n = files.len();
                self.convert.set_label(&if n == 1 { "Convert".to_string() } else { format!("Convert {n} files") });
            }
        }
    }

    fn load_save_settings(&self) {
        let folder = self.settings.borrow().save_folder.clone();
        match folder {
            Some(d) => {
                if self.row_save.selected() != 1 {
                    self.row_save.set_selected(1);
                }
                self.row_folder.set_subtitle(&d);
                self.row_folder.set_visible(true);
            }
            None => {
                if self.row_save.selected() != 0 {
                    self.row_save.set_selected(0);
                }
                self.row_folder.set_visible(false);
            }
        }
    }

    fn choose_folder(self: &Rc<Self>) {
        let dlg = gtk::FileDialog::builder().title("Save converted files in…").modal(true).build();
        let me = self.clone();
        dlg.select_folder(Some(&self.window), None::<&gio::Cancellable>, move |res| {
            match res.ok().and_then(|f| f.path()) {
                Some(p) => {
                    me.settings.borrow_mut().save_folder = Some(p.to_string_lossy().into_owned());
                    let _ = me.settings.borrow().save();
                }
                None => {
                    if me.settings.borrow().save_folder.is_none() {
                        me.row_save.set_selected(0);
                    }
                }
            }
            me.load_save_settings();
            me.update_preview();
        });
    }

    // ---- Queue ------------------------------------------------------------

    fn enqueue_selection(self: &Rc<Self>) {
        let Some(g) = self.goal.get() else { return };
        let o = self.opts.borrow().clone();
        let files: Vec<FileInfo> = self.files.borrow_mut().drain(..).collect();
        let n = files.len();
        for f in files {
            let id = self.ids.fetch_add(1, Ordering::SeqCst);
            let out_dir = self.out_dir_for(&f);
            self.add_job(id, f, g, o.clone(), out_dir, JobState::Waiting);
        }
        self.goal.set(None);
        self.refresh();
        self.stack.set_visible_child_name("queue");
        self.toast(&if n == 1 { "Added to the queue".to_string() } else { format!("Added {n} files to the queue") });
        self.pump();
    }

    fn add_proposal(self: &Rc<Self>, id: u64, p: Proposal) {
        let engines = self.engines.borrow().clone();
        let f = media::inspect(&p.path, &engines);
        let out_dir = p.path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
        self.add_job(id, f, p.goal, p.options, out_dir, JobState::Proposed(p.reason));
        self.queue_page.set_needs_attention(true);
        self.toast("Phosphor proposed a conversion. It waits for you in the queue.");
    }

    fn add_job(self: &Rc<Self>, id: u64, file: FileInfo, goal: Goal, opts: Options, out_dir: PathBuf, state: JobState) {
        let name = Path::new(&file.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let v = gtk::Box::new(gtk::Orientation::Vertical, 6);
        v.add_css_class("pc-job");
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let title = gtk::Label::new(Some(&format!("{name}  →  {}", goal.title())));
        title.set_xalign(0.0);
        title.set_hexpand(true);
        title.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        title.add_css_class("heading");
        let st = gtk::Label::new(Some(state.word()));
        st.add_css_class("dim-label");
        top.append(&title);
        top.append(&st);
        v.append(&top);
        let reason_text = match &state {
            JobState::Proposed(Some(r)) => format!("Proposed by Phosphor: {r}"),
            JobState::Proposed(None) => "Proposed by Phosphor. Nothing runs until you press Start.".into(),
            _ => String::new(),
        };
        let step = label(&reason_text, &["caption", "pc-green"]);
        step.set_visible(!reason_text.is_empty());
        v.append(&step);
        let bar = gtk::ProgressBar::new();
        bar.set_visible(!matches!(state, JobState::Proposed(_)));
        v.append(&bar);
        let notes = label("", &["caption", "dim-label"]);
        notes.set_visible(false);
        v.append(&notes);
        let error = label("", &["error", "caption"]);
        error.set_selectable(true);
        error.set_visible(false);
        v.append(&error);

        let btns = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let mk = |text: &str, cls: &[&str]| {
            let b = gtk::Button::with_label(text);
            for c in cls {
                b.add_css_class(c);
            }
            b.set_visible(false);
            btns.append(&b);
            b
        };
        let start = mk("Start", &["suggested-action"]);
        let dismiss = mk("Dismiss", &[]);
        let cancel = mk("Cancel", &[]);
        let show = mk("Show in folder", &[]);
        let open = mk("Open", &[]);
        v.append(&btns);

        let expander = gtk::Expander::new(Some("Commands"));
        let ebox = gtk::Box::new(gtk::Orientation::Vertical, 6);
        ebox.set_margin_top(6);
        let commands = label("", &["pc-mono"]);
        commands.set_selectable(true);
        ebox.append(&commands);
        let cb = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let copy = gtk::Button::with_label("Copy");
        let term = gtk::Button::with_label(if phosphor_convert::engines::find_program("pt-term").is_some() { "Open in Pt" } else { "Open terminal" });
        cb.append(&copy);
        cb.append(&term);
        ebox.append(&cb);
        expander.set_child(Some(&ebox));
        v.append(&expander);

        let row = gtk::ListBoxRow::new();
        row.set_activatable(false);
        row.set_child(Some(&v));
        self.queue_list.append(&row);

        let w = JobWidgets { row, state: st, step, bar, notes, error, commands, expander, start, dismiss, cancel, show, open };
        let me = self.clone();
        w.start.connect_clicked(move |_| me.start_proposed(id));
        let me = self.clone();
        w.dismiss.connect_clicked(move |_| me.remove_job(id));
        let me = self.clone();
        w.cancel.connect_clicked(move |_| me.cancel_job(id));
        let me = self.clone();
        w.show.connect_clicked(move |_| me.show_output(id, false));
        let me = self.clone();
        w.open.connect_clicked(move |_| me.show_output(id, true));
        let me = self.clone();
        copy.connect_clicked(move |_| me.copy_commands(id));
        let me = self.clone();
        term.connect_clicked(move |_| me.open_terminal(id));

        let job = Job { id, file, goal, opts, out_dir, state, plan: None, cancel: Arc::new(AtomicBool::new(false)), w };
        // Show the planned commands right away (proposals especially).
        let work = runner::work_dir_for(&job.out_dir, id);
        match self.plan_for(&job.file, job.goal, &job.opts, &job.out_dir, &work) {
            Ok(p) => {
                job.w.commands.set_text(&display_commands(&p));
                if !p.notes.is_empty() {
                    job.w.notes.set_text(&p.notes.join("\n"));
                    job.w.notes.set_visible(true);
                }
            }
            Err(e) => job.w.commands.set_text(&format!("(can't plan this yet: {e})")),
        }
        self.jobs.borrow_mut().push(job);
        self.sync_job(id);
        self.update_queue_chrome();
    }

    fn update_queue_chrome(&self) {
        let jobs = self.jobs.borrow();
        let any = !jobs.is_empty();
        self.queue_list.set_visible(any);
        self.queue_empty.set_visible(!any);
        self.queue_clear.set_visible(jobs.iter().any(|j| matches!(j.state, JobState::Done(_) | JobState::Failed(_) | JobState::Cancelled)));
        let active = jobs.iter().filter(|j| matches!(j.state, JobState::Waiting | JobState::Running | JobState::Proposed(_))).count();
        self.queue_page.set_badge_number(active as u32);
        // Publish for the bus.
        let status: Vec<serde_json::Value> = jobs
            .iter()
            .map(|j| {
                json!({
                    "job": j.id,
                    "file": j.file.path,
                    "goal": j.goal.id(),
                    "state": j.state.word().to_lowercase(),
                    "progress": j.w.bar.fraction(),
                    "output": match &j.state { JobState::Done(p) => Some(p.to_string_lossy().into_owned()), _ => None },
                    "error": match &j.state { JobState::Failed(e) => Some(e.clone()), _ => None },
                })
            })
            .collect();
        *self.status_shared.lock().unwrap() = status;
    }

    fn sync_job(&self, id: u64) {
        let jobs = self.jobs.borrow();
        let Some(j) = jobs.iter().find(|j| j.id == id) else { return };
        let w = &j.w;
        w.state.set_text(j.state.word());
        let proposed = matches!(j.state, JobState::Proposed(_));
        w.start.set_visible(proposed);
        w.dismiss.set_visible(proposed || matches!(j.state, JobState::Failed(_) | JobState::Cancelled | JobState::Done(_)));
        w.dismiss.set_label(if proposed { "Dismiss" } else { "Remove" });
        w.cancel.set_visible(matches!(j.state, JobState::Waiting | JobState::Running));
        let done = matches!(j.state, JobState::Done(_));
        w.show.set_visible(done);
        w.open.set_visible(done);
        w.bar.set_visible(!proposed);
        match &j.state {
            JobState::Done(p) => {
                w.bar.set_fraction(1.0);
                w.step.set_text(&format!("Saved {}", p.display()));
                w.step.set_visible(true);
                w.error.set_visible(false);
            }
            JobState::Failed(e) => {
                w.error.set_text(e);
                w.error.set_visible(true);
                w.step.set_visible(false);
                w.expander.set_expanded(true);
            }
            JobState::Cancelled => {
                w.step.set_text("Cancelled. Nothing was saved.");
                w.step.set_visible(true);
            }
            _ => {}
        }
    }

    fn start_proposed(self: &Rc<Self>, id: u64) {
        if let Some(j) = self.jobs.borrow_mut().iter_mut().find(|j| j.id == id) {
            if matches!(j.state, JobState::Proposed(_)) {
                j.state = JobState::Waiting;
                j.w.step.set_visible(false);
            }
        }
        self.sync_job(id);
        self.update_queue_chrome();
        self.pump();
    }

    fn remove_job(self: &Rc<Self>, id: u64) {
        let mut jobs = self.jobs.borrow_mut();
        if let Some(pos) = jobs.iter().position(|j| j.id == id) {
            if matches!(jobs[pos].state, JobState::Running) {
                return;
            }
            let j = jobs.remove(pos);
            self.queue_list.remove(&j.w.row);
        }
        drop(jobs);
        self.update_queue_chrome();
    }

    fn clear_finished(self: &Rc<Self>) {
        let ids: Vec<u64> = self
            .jobs
            .borrow()
            .iter()
            .filter(|j| matches!(j.state, JobState::Done(_) | JobState::Failed(_) | JobState::Cancelled))
            .map(|j| j.id)
            .collect();
        for id in ids {
            self.remove_job(id);
        }
    }

    fn cancel_job(self: &Rc<Self>, id: u64) {
        let mut jobs = self.jobs.borrow_mut();
        let Some(j) = jobs.iter_mut().find(|j| j.id == id) else { return };
        match j.state {
            JobState::Running => j.cancel.store(true, Ordering::SeqCst),
            JobState::Waiting => j.state = JobState::Cancelled,
            _ => {}
        }
        drop(jobs);
        self.sync_job(id);
        self.update_queue_chrome();
    }

    /// Starts the next waiting job if nothing is running. One at a time:
    /// encoders already use every core.
    fn pump(self: &Rc<Self>) {
        if self.running.get().is_some() {
            return;
        }
        let next = self.jobs.borrow().iter().find(|j| j.state == JobState::Waiting).map(|j| j.id);
        let Some(id) = next else { return };
        let (file, goal, opts, out_dir, cancel) = {
            let jobs = self.jobs.borrow();
            let j = jobs.iter().find(|j| j.id == id).unwrap();
            (j.file.clone(), j.goal, j.opts.clone(), j.out_dir.clone(), j.cancel.clone())
        };
        let work = runner::work_dir_for(&out_dir, id);
        match self.plan_for(&file, goal, &opts, &out_dir, &work) {
            Err(e) => {
                if let Some(j) = self.jobs.borrow_mut().iter_mut().find(|j| j.id == id) {
                    j.state = JobState::Failed(e.to_string());
                }
                self.sync_job(id);
                self.update_queue_chrome();
                self.pump();
            }
            Ok(p) => {
                if let Some(j) = self.jobs.borrow_mut().iter_mut().find(|j| j.id == id) {
                    j.state = JobState::Running;
                    j.w.commands.set_text(&display_commands(&p));
                    j.w.notes.set_text(&p.notes.join("\n"));
                    j.w.notes.set_visible(!p.notes.is_empty());
                    j.plan = Some(p.clone());
                }
                self.running.set(Some(id));
                self.sync_job(id);
                self.update_queue_chrome();
                let tx = self.events.clone();
                std::thread::spawn(move || {
                    runner::run(&p, cancel, move |ev| {
                        let _ = tx.send_blocking((id, ev));
                    });
                });
            }
        }
    }

    fn on_event(self: &Rc<Self>, id: u64, ev: Event) {
        let mut finished = false;
        {
            let mut jobs = self.jobs.borrow_mut();
            let Some(j) = jobs.iter_mut().find(|j| j.id == id) else { return };
            match ev {
                Event::Step { label, .. } => {
                    j.w.step.set_text(&format!("{label}…"));
                    j.w.step.set_visible(true);
                }
                Event::Progress(Some(f)) => j.w.bar.set_fraction(f),
                Event::Progress(None) => j.w.bar.pulse(),
                Event::Done(r) => {
                    finished = true;
                    j.state = match r {
                        Ok(p) => JobState::Done(p),
                        Err(e) if e == "Cancelled" => JobState::Cancelled,
                        Err(e) => JobState::Failed(e),
                    };
                }
            }
        }
        if finished {
            self.running.set(None);
            self.sync_job(id);
            let msg = match self.jobs.borrow().iter().find(|j| j.id == id).map(|j| j.state.clone()) {
                Some(JobState::Done(p)) => Some(format!("Saved {}", p.file_name().unwrap_or_default().to_string_lossy())),
                Some(JobState::Failed(_)) => Some("A conversion failed. The queue shows why.".into()),
                _ => None,
            };
            if let Some(m) = msg {
                self.toast(&m);
            }
            self.update_queue_chrome();
            self.pump();
        } else {
            // Keep progress visible to the bus without rebuilding everything each tick.
            if let Some(v) = self.status_shared.lock().unwrap().iter_mut().find(|v| v["job"] == id) {
                if let Some(j) = self.jobs.borrow().iter().find(|j| j.id == id) {
                    v["progress"] = json!(j.w.bar.fraction());
                }
            }
        }
    }

    fn show_output(&self, id: u64, open: bool) {
        let Some(p) = self.jobs.borrow().iter().find(|j| j.id == id).and_then(|j| match &j.state {
            JobState::Done(p) => Some(p.clone()),
            _ => None,
        }) else {
            return;
        };
        let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&p)));
        if open {
            launcher.launch(Some(&self.window), None::<&gio::Cancellable>, |_| {});
        } else {
            launcher.open_containing_folder(Some(&self.window), None::<&gio::Cancellable>, |_| {});
        }
    }

    fn commands_of(&self, id: u64) -> Option<(String, PathBuf)> {
        let jobs = self.jobs.borrow();
        let j = jobs.iter().find(|j| j.id == id)?;
        Some((j.w.commands.text().to_string(), j.out_dir.clone()))
    }

    fn copy_commands(&self, id: u64) {
        if let Some((text, _)) = self.commands_of(id) {
            self.window.clipboard().set_text(&text);
            self.toast("Commands copied");
        }
    }

    fn open_terminal(&self, id: u64) {
        let Some((text, dir)) = self.commands_of(id) else { return };
        self.window.clipboard().set_text(&text);
        let d = dir.to_string_lossy().into_owned();
        let candidates: [(&str, Vec<String>); 6] = [
            // Pt ignores -d without --new-window (found while building Fi).
            ("pt-term", vec!["--new-window".into(), format!("--working-directory={d}")]),
            ("ptyxis", vec!["--new-window".into(), format!("--working-directory={d}")]),
            ("kgx", vec![format!("--working-directory={d}")]),
            ("gnome-terminal", vec![format!("--working-directory={d}")]),
            ("konsole", vec!["--workdir".into(), d.clone()]),
            ("xfce4-terminal", vec![format!("--working-directory={d}")]),
        ];
        for (prog, args) in candidates {
            if phosphor_convert::engines::find_program(prog).is_some() {
                let ok = phosphor_convert::engines::host_command(prog).args(&args).spawn().is_ok();
                if ok {
                    self.toast("Commands copied. Paste them into the terminal to run them yourself.");
                    return;
                }
            }
        }
        self.toast("No terminal found. The commands are copied.");
    }

    fn toast(&self, text: &str) {
        let t = adw::Toast::builder().title(text).timeout(4).build();
        self.toasts.add_toast(t);
    }

    // ---- Bus --------------------------------------------------------------

    fn start_bus(self: &Rc<Self>) {
        self.bus_enabled.store(true, Ordering::SeqCst);
        if self.bus_started.get() {
            // Already listening from earlier; make sure the socket file is back.
            if bus::socket_path().is_some_and(|p| !p.exists()) {
                self.bus_started.set(false);
            } else {
                return;
            }
        }
        let h: Arc<dyn Handler> = self.bus_handler.clone();
        match bus::serve(h) {
            Ok(_) => self.bus_started.set(true),
            Err(e) => self.toast(&format!("Phosphor bus: {e}")),
        }
    }

    fn stop_bus(&self) {
        self.bus_enabled.store(false, Ordering::SeqCst);
        bus::stop();
    }

    // ---- Dialogs ----------------------------------------------------------

    fn show_engines(self: &Rc<Self>) {
        let dlg = adw::PreferencesDialog::new();
        dlg.set_title("Engines");
        let page = adw::PreferencesPage::new();
        let e = self.engines.borrow().clone();
        let group = adw::PreferencesGroup::builder()
            .title("Conversion engines")
            .description(format!(
                "Phosphor Convert runs these programs from your system ({}). It bundles none of them and never downloads anything.",
                self.distro.label()
            ))
            .build();
        let again = gtk::Button::with_label("Check again");
        again.add_css_class("flat");
        let me = self.clone();
        let d2 = dlg.clone();
        again.connect_clicked(move |_| {
            d2.close();
            me.detect_engines(true);
        });
        group.set_header_suffix(Some(&again));
        for id in EngineId::ALL {
            let row = adw::ActionRow::builder().title(id.name()).build();
            row.set_use_markup(false);
            if e.has(id) {
                row.set_subtitle(&format!("{} · {}\n{}", id.purpose(), id.licence(), e.launcher_text(id).unwrap_or_default()));
                let ok = gtk::Image::from_icon_name("object-select-symbolic");
                ok.add_css_class("success");
                row.add_prefix(&ok);
            } else {
                let cmd = install_command(self.distro, id);
                row.set_subtitle(&format!("{} — not installed\n{cmd}", id.purpose()));
                let warn = gtk::Image::from_icon_name("dialog-warning-symbolic");
                warn.add_css_class("warning");
                row.add_prefix(&warn);
                let copy = gtk::Button::from_icon_name("edit-copy-symbolic");
                copy.set_tooltip_text(Some("Copy the install command"));
                copy.add_css_class("flat");
                copy.set_valign(gtk::Align::Center);
                let me = self.clone();
                copy.connect_clicked(move |_| {
                    me.window.clipboard().set_text(&cmd);
                    me.toast("Install command copied");
                });
                row.add_suffix(&copy);
            }
            row.set_subtitle_selectable(true);
            group.add(&row);
        }
        page.add(&group);
        if e.ffmpeg.is_some() {
            let g = adw::PreferencesGroup::builder().title("H.264 video (MP4 goals)").build();
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            match e.ffmpeg_caps.h264() {
                Some(enc) => {
                    row.set_title(&format!("Working encoder: {enc}"));
                    row.set_subtitle(match enc {
                        "libx264" => "x264: best quality per MB, two-pass for exact sizes.",
                        "h264_nvenc" => "Your NVIDIA GPU's encoder. Fast; sizes are a little less exact than two-pass x264.",
                        _ => "Cisco's OpenH264. Works everywhere; lower quality per MB.",
                    });
                }
                None => {
                    row.set_title("No working H.264 encoder");
                    let notice = h264_notice(self.distro);
                    row.set_subtitle(&notice);
                    row.set_subtitle_selectable(true);
                    let copy = gtk::Button::from_icon_name("edit-copy-symbolic");
                    copy.add_css_class("flat");
                    copy.set_valign(gtk::Align::Center);
                    copy.set_tooltip_text(Some("Copy the commands"));
                    let cmds: String = notice.lines().filter(|l| l.starts_with("sudo ")).collect::<Vec<_>>().join("\n");
                    let me = self.clone();
                    copy.connect_clicked(move |_| {
                        me.window.clipboard().set_text(&cmds);
                        me.toast("Commands copied");
                    });
                    row.add_suffix(&copy);
                }
            }
            g.add(&row);
            page.add(&g);
        }
        dlg.add(&page);
        dlg.present(Some(&self.window));
    }

    fn show_preferences(self: &Rc<Self>) {
        let dlg = adw::PreferencesDialog::new();
        let page = adw::PreferencesPage::new();
        let look = adw::PreferencesGroup::builder().title("Look").build();
        let look_row = adw::ComboRow::builder().title("Theme").model(&string_list(&["Phosphor Modern", "Follow the system"])).build();
        look_row.set_selected(if self.settings.borrow().look == "system" { 1 } else { 0 });
        let me = self.clone();
        look_row.connect_selected_notify(move |r| {
            let l = if r.selected() == 1 { Look::System } else { Look::PhosphorModern };
            me.themer.apply(l);
            me.settings.borrow_mut().look = l.id().into();
            let _ = me.settings.borrow().save();
        });
        look.add(&look_row);
        page.add(&look);

        let pg = adw::PreferencesGroup::builder()
            .title("Phosphor")
            .description(
                "When on, Phosphor (or another local model runner) can look at files and propose conversions over a private socket \
only you can open. It can never start one: proposals wait in the queue for you to press Start. Off by default.",
            )
            .build();
        let sw = adw::SwitchRow::builder()
            .title("Phosphor bus")
            .subtitle(bus::socket_path().map(|p| p.display().to_string()).unwrap_or_else(|| "Unavailable: XDG_RUNTIME_DIR is not set".into()))
            .active(self.bus_enabled.load(Ordering::SeqCst))
            .build();
        sw.set_use_markup(false);
        let me = self.clone();
        sw.connect_active_notify(move |r| {
            let on = r.is_active();
            me.settings.borrow_mut().bus_enabled = on;
            let _ = me.settings.borrow().save();
            if on {
                me.start_bus();
            } else {
                me.stop_bus();
            }
        });
        pg.add(&sw);
        page.add(&pg);
        dlg.add(&page);
        dlg.present(Some(&self.window));
    }

    fn show_about(&self) {
        let about = adw::AboutDialog::builder()
            .application_name("Phosphor Convert")
            .application_icon(APP_ID)
            .developer_name("Dennis Walter Godowsky (Cate-Tech)")
            .version(VERSION)
            .website(REPO)
            .issue_url(format!("{REPO}/issues"))
            .copyright("© 2026 Dennis Walter Godowsky")
            .license_type(gtk::License::Custom)
            .license(
                "Phosphor Convert is free software: you can redistribute it and/or modify it under the terms of the \
GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or \
(at your option) any later version.\n\nIt has no telemetry and no network code. The name and icon are trademarks; \
see TRADEMARKS.md. The engines it runs (FFmpeg, ImageMagick, Pandoc, LibreOffice, libheif) are separate programs \
under their own licences.",
            )
            .comments("Drag a file in, pick what you want, done. Every command it runs is shown, so you can learn the terminal by using it.")
            .build();
        about.present(Some(&self.window));
    }
}

/// The commands as a person would type them: the private work folder is
/// replaced by the real output folder and name, and Convert's own path by its
/// command name (an AppImage's path changes every run).
pub fn display_commands(p: &Plan) -> String {
    let result = p.result.to_string_lossy().into_owned();
    let output = p.output.to_string_lossy().into_owned();
    let work = p.work_dir.to_string_lossy().into_owned();
    let out_dir = p.output.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let exe = std::env::current_exe().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    p.steps
        .iter()
        .map(|s| {
            let mut st = s.clone();
            if !exe.is_empty() && st.program == exe {
                st.program = "phosphor-convert".into();
            } else if !st.program.contains(' ') {
                // "ffmpeg", not "/usr/bin/ffmpeg": it is on PATH, and it reads better.
                if let Some(base) = Path::new(&st.program).file_name().map(|b| b.to_string_lossy().into_owned()) {
                    if phosphor_convert::engines::find_program(&base).as_deref() == Some(st.program.as_str()) {
                        st.program = base;
                    }
                }
            }
            // Flags only the queue needs (progress pipe, no prompts) are left out,
            // so the command is the one a person would type.
            let mut i = 0;
            while i < st.args.len() {
                match st.args[i].as_str() {
                    "-nostdin" | "-y" | "-nostats" => {
                        st.args.remove(i);
                    }
                    "-progress" | "-loglevel" if i + 1 < st.args.len() => {
                        st.args.drain(i..i + 2);
                    }
                    _ => i += 1,
                }
            }
            for a in st.args.iter_mut() {
                *a = a.replace(&result, &output).replace(&work, &out_dir);
            }
            st.shell_line()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[allow(dead_code)]
fn kind_icon(k: Kind) -> &'static str {
    match k {
        Kind::Video => "video-x-generic-symbolic",
        Kind::Audio => "audio-x-generic-symbolic",
        Kind::Image | Kind::Heic => "image-x-generic-symbolic",
        _ => "text-x-generic-symbolic",
    }
}
