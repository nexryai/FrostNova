use crate::preview::{self, Kind};
use gtk::{gdk, gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

#[derive(Clone)]
struct Entry {
    path: PathBuf,
    name: String,
    directory: bool,
    icon: gio::Icon,
}

struct ActiveDrag {
    source: gtk::DragSource,
    path: PathBuf,
    copy_at_start: bool,
}

struct Browser {
    window: gtk::ApplicationWindow,
    stack: gtk::Stack,
    location: gtk::Entry,
    search: gtk::SearchEntry,
    message: gtk::Label,
    title: gtk::Label,
    back: gtk::Button,
    forward: gtk::Button,
    up: gtk::Button,
    views: gtk::Stack,
    store: gio::ListStore,
    filter: gtk::CustomFilter,
    selection: gtk::SingleSelection,
    preview: Rc<preview::View>,
    history: RefCell<Vec<PathBuf>>,
    position: Cell<usize>,
    show_hidden: Cell<bool>,
    image_path: RefCell<Option<PathBuf>>,
    previous_photo: gtk::Button,
    next_photo: gtk::Button,
    clipboard: RefCell<Option<(PathBuf, bool)>>,
    transferring: Cell<bool>,
    active_drag: RefCell<Option<ActiveDrag>>,
}

pub fn open(app: &gtk::Application, requested: Option<&Path>) {
    let home = glib::home_dir();
    let initial = requested.map(|path| {
        if path.is_relative() {
            std::env::current_dir()
                .unwrap_or_else(|_| home.clone())
                .join(path)
        } else {
            path.to_owned()
        }
    });
    let directory = initial
        .as_deref()
        .map(|path| {
            if path.is_file() {
                path.parent().unwrap_or(&home)
            } else {
                path
            }
        })
        .unwrap_or(&home)
        .to_owned();

    install_style();
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("sway-finder")
        .decorated(false)
        .default_width(1000)
        .default_height(650)
        .build();
    window.add_css_class("finder");
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let mango = desktop
        .split(':')
        .any(|value| value.eq_ignore_ascii_case("mango") || value.eq_ignore_ascii_case("mangowm"));
    if (mango || std::env::var_os("SWAY_FINDER_TRANSPARENT").is_some())
        && std::env::var_os("SWAY_FINDER_OPAQUE").is_none()
    {
        window.add_css_class("transparent");
    }

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let header = gtk::HeaderBar::new();
    header.add_css_class("finder-header");
    header.set_show_title_buttons(false);
    let back = button("go-previous-symbolic", "Back");
    let forward = button("go-next-symbolic", "Forward");
    let up = button("go-up-symbolic", "Parent folder");
    for control in [&back, &forward, &up] {
        header.pack_start(control);
    }
    let location = gtk::Entry::builder()
        .placeholder_text("Enter a folder path")
        .hexpand(true)
        .build();
    location.add_css_class("location");
    header.set_title_widget(Some(&location));
    let actions = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text("File actions")
        .build();
    let menu = gio::Menu::new();
    menu.append(Some("New Folder"), Some("win.new-folder"));
    menu.append(Some("Copy"), Some("win.copy"));
    menu.append(Some("Cut"), Some("win.cut"));
    menu.append(Some("Paste"), Some("win.paste"));
    menu.append(Some("Rename Selected"), Some("win.rename"));
    menu.append(Some("Move Selected to Trash"), Some("win.trash"));
    menu.append(Some("Show Hidden Files"), Some("win.hidden"));
    menu.append(Some("Reload Folder"), Some("win.reload"));
    actions.set_menu_model(Some(&menu));
    let switch_view = button("view-list-symbolic", "Switch between grid and list");
    let search_toggle = button("system-search-symbolic", "Search this folder");
    header.pack_end(&actions);
    header.pack_end(&switch_view);
    header.pack_end(&search_toggle);
    root.append(&header);

    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Filter files by name")
        .build();
    let find = search.clone();
    let filter = gtk::CustomFilter::new(move |object| {
        object
            .downcast_ref::<glib::BoxedAnyObject>()
            .unwrap()
            .borrow::<Entry>()
            .name
            .to_lowercase()
            .contains(&find.text().to_lowercase())
    });
    let filtered = gtk::FilterListModel::new(Some(store.clone()), Some(filter.clone()));
    let selection = gtk::SingleSelection::new(Some(filtered));
    selection.set_autoselect(false);
    selection.set_can_unselect(true);
    let drag_browser = Rc::new(RefCell::new(std::rc::Weak::<Browser>::new()));
    let grid = gtk::GridView::new(Some(selection.clone()), Some(factory(true, &drag_browser)));
    grid.set_max_columns(12);
    grid.add_css_class("file-grid");
    let list = gtk::ListView::new(Some(selection.clone()), Some(factory(false, &drag_browser)));
    list.add_css_class("file-list");
    let views = gtk::Stack::new();
    for (widget, name) in [
        (grid.upcast_ref::<gtk::Widget>(), "grid"),
        (list.upcast_ref(), "list"),
    ] {
        let scroller = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .hexpand(true)
            .child(widget)
            .build();
        views.add_named(&scroller, Some(name));
    }
    let message = gtk::Label::builder().xalign(0.0).wrap(true).build();
    message.add_css_class("status");
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let search_bar = gtk::SearchBar::new();
    search_bar.set_child(Some(&search));
    search_bar.connect_entry(&search);
    search_bar.set_show_close_button(true);
    content.append(&search_bar);
    content.append(&views);
    content.append(&message);
    let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 3);
    sidebar.add_css_class("sidebar");
    let files = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    files.append(&sidebar);
    files.append(&content);

    let preview = preview::View::new();
    let preview_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let preview_bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    preview_bar.add_css_class("preview-bar");
    let close_preview = button("go-previous-symbolic", "Back to files");
    let previous_photo = button("go-previous-symbolic", "Previous photo");
    let next_photo = button("go-next-symbolic", "Next photo");
    let title = gtk::Label::builder()
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::Middle)
        .build();
    for widget in [
        close_preview.upcast_ref::<gtk::Widget>(),
        title.upcast_ref(),
        previous_photo.upcast_ref(),
        next_photo.upcast_ref(),
    ] {
        preview_bar.append(widget);
    }
    preview_page.append(&preview_bar);
    preview_page.append(&preview.root);
    let stack = gtk::Stack::new();
    stack.add_named(&files, Some("files"));
    stack.add_named(&preview_page, Some("preview"));
    root.append(&stack);
    window.set_child(Some(&root));

    let browser = Rc::new(Browser {
        window,
        stack,
        location,
        search,
        message,
        title,
        back,
        forward,
        up,
        views,
        store,
        filter,
        selection,
        preview,
        history: RefCell::new(vec![directory]),
        position: Cell::new(0),
        show_hidden: Cell::new(false),
        image_path: RefCell::new(None),
        previous_photo: previous_photo.clone(),
        next_photo: next_photo.clone(),
        clipboard: RefCell::new(None),
        transferring: Cell::new(false),
        active_drag: RefCell::new(None),
    });
    drag_browser.replace(Rc::downgrade(&browser));
    add_drop_target(&browser.views, &drag_browser, |browser| {
        browser
            .active_drag
            .borrow()
            .is_none()
            .then(|| browser.current())
    });
    let weak = Rc::downgrade(&browser);
    context_menu(
        &browser.views,
        &[
            &[
                ("New Folder", "win.new-folder", "folder-new-symbolic"),
                ("Paste", "win.paste", "edit-paste-symbolic"),
            ],
            &[("Reload Folder", "win.reload", "view-refresh-symbolic")],
        ],
        move |widget, x, y| {
            let Some(browser) = weak.upgrade() else {
                return false;
            };
            let mut picked = widget.pick(x, y, gtk::PickFlags::DEFAULT);
            while let Some(child) = picked {
                if child.has_css_class("file-item") {
                    return false;
                }
                picked = child.parent();
            }
            browser.selection.unselect_all();
            true
        },
    );
    for (label, icon, path) in places(&home) {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(&gtk::Image::from_icon_name(icon));
        row.append(&gtk::Label::new(Some(label)));
        let place = gtk::Button::builder().child(&row).build();
        place.add_css_class("flat");
        sidebar.append(&place);
        let destination = path.clone();
        add_drop_target(&place, &drag_browser, move |_| Some(destination.clone()));
        let weak = Rc::downgrade(&browser);
        place.connect_clicked(move |_| {
            if let Some(browser) = weak.upgrade() {
                browser.visit(path.clone());
            }
        });
    }

    connect(&browser, &browser.back, |browser| browser.step(-1));
    connect(&browser, &browser.forward, |browser| browser.step(1));
    connect(&browser, &browser.up, |browser| browser.parent());
    connect(&browser, &close_preview, |browser| browser.close_preview());
    connect(&browser, &previous_photo, |browser| {
        browser.adjacent_photo(-1)
    });
    connect(&browser, &next_photo, |browser| browser.adjacent_photo(1));
    connect(&browser, &switch_view, |browser| {
        let list = browser.views.visible_child_name().as_deref() == Some("list");
        browser
            .views
            .set_visible_child_name(if list { "grid" } else { "list" });
    });
    search_toggle
        .connect_clicked(move |_| search_bar.set_search_mode(!search_bar.is_search_mode()));
    let weak = Rc::downgrade(&browser);
    browser.location.connect_activate(move |location| {
        if let Some(browser) = weak.upgrade() {
            let text = location.text();
            let path = text
                .strip_prefix("~/")
                .map(|path| glib::home_dir().join(path))
                .unwrap_or_else(|| PathBuf::from(text.as_str()));
            let path = if path.is_absolute() {
                path
            } else {
                browser.current().join(path)
            };
            browser.activate(&path);
        }
    });
    let filter = browser.filter.clone();
    browser
        .search
        .connect_search_changed(move |_| filter.changed(gtk::FilterChange::Different));
    let weak = Rc::downgrade(&browser);
    grid.connect_activate(move |_, position| {
        if let Some(browser) = weak.upgrade() {
            browser.activate_position(position);
        }
    });
    let weak = Rc::downgrade(&browser);
    list.connect_activate(move |_, position| {
        if let Some(browser) = weak.upgrade() {
            browser.activate_position(position);
        }
    });
    bind(
        app,
        &browser,
        "new-folder",
        &["<Control><Shift>n"],
        |browser| browser.edit_name(false),
    );
    bind(app, &browser, "rename", &["F2"], |browser| {
        browser.edit_name(true)
    });
    bind(app, &browser, "trash", &["Delete"], Browser::trash);
    bind(app, &browser, "open-item", &[], |browser| {
        if let Some(item) = browser.selected() {
            browser.activate(&item.path);
        }
    });
    bind(app, &browser, "copy", &["<Control>c"], |browser| {
        browser.stage(false)
    });
    bind(app, &browser, "cut", &["<Control>x"], |browser| {
        browser.stage(true)
    });
    bind(app, &browser, "paste", &["<Control>v"], Browser::paste);
    bind(app, &browser, "hidden", &["<Control>h"], |browser| {
        browser.show_hidden.set(!browser.show_hidden.get());
        browser.refresh();
    });
    bind(app, &browser, "reload", &["<Control>r", "F5"], |browser| {
        browser.refresh()
    });
    bind(app, &browser, "location", &["<Control>l"], |browser| {
        browser.location.grab_focus();
        browser.location.select_region(0, -1);
    });
    bind(app, &browser, "back", &["<Alt>Left"], |browser| {
        browser.step(-1)
    });
    bind(app, &browser, "forward", &["<Alt>Right"], |browser| {
        browser.step(1)
    });
    bind(app, &browser, "parent", &["<Alt>Up"], |browser| {
        browser.parent()
    });
    bind(app, &browser, "close-preview", &["Escape"], |browser| {
        let source = browser.active_drag.take();
        if let Some(drag) = source {
            drag.source.drag_cancel();
        } else if browser.stack.visible_child_name().as_deref() == Some("preview") {
            browser.close_preview();
        } else {
            browser.search.set_text("");
        }
    });
    browser.refresh();
    if let Some(path) = initial.filter(|path| path.is_file()) {
        browser.activate(&path);
    }
    // Retain the browser for the window lifetime, and release it on destruction.
    let owner = RefCell::new(Some(browser.clone()));
    browser.window.connect_destroy(move |_| {
        if let Some(browser) = owner.borrow_mut().take() {
            browser.preview.stop();
        }
    });
    browser.window.present();
}

impl Browser {
    fn current(&self) -> PathBuf {
        self.history.borrow()[self.position.get()].clone()
    }

    fn visit(&self, path: PathBuf) {
        match fs::read_dir(&path) {
            Ok(_) => {
                if path != self.current() {
                    let mut history = self.history.borrow_mut();
                    history.truncate(self.position.get() + 1);
                    history.push(path);
                    self.position.set(history.len() - 1);
                }
                self.search.set_text("");
                self.close_preview();
                self.refresh();
            }
            Err(error) => self.message.set_text(&error.to_string()),
        }
    }

    fn step(&self, delta: isize) {
        let Some(position) = self.position.get().checked_add_signed(delta) else {
            return;
        };
        if position < self.history.borrow().len() {
            self.position.set(position);
            self.close_preview();
            self.refresh();
        }
    }

    fn parent(&self) {
        if let Some(parent) = self.current().parent() {
            self.visit(parent.to_owned());
        }
    }

    fn refresh(&self) {
        let path = self.current();
        self.location.set_text(&path.to_string_lossy());
        self.back.set_sensitive(self.position.get() > 0);
        self.forward
            .set_sensitive(self.position.get() + 1 < self.history.borrow().len());
        self.up.set_sensitive(path.parent().is_some());
        self.store.remove_all();
        let children = match fs::read_dir(path) {
            Ok(children) => children,
            Err(error) => {
                self.message.set_text(&error.to_string());
                return;
            }
        };
        let mut entries: Vec<_> = children
            .filter_map(Result::ok)
            .filter_map(|child| {
                let name = child.file_name().to_string_lossy().into_owned();
                if !self.show_hidden.get() && name.starts_with('.') {
                    return None;
                }
                let path = child.path();
                let directory = path.is_dir();
                let icon = if directory {
                    gio::ThemedIcon::new("folder").upcast()
                } else {
                    let (content_type, _) = gio::content_type_guess(Some(&path), None);
                    gio::content_type_get_icon(&content_type)
                };
                Some(Entry {
                    directory,
                    path,
                    name,
                    icon,
                })
            })
            .collect();
        entries.sort_by(|a, b| {
            b.directory
                .cmp(&a.directory)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        self.message.set_text(&format!("{} items", entries.len()));
        let items: Vec<_> = entries.into_iter().map(glib::BoxedAnyObject::new).collect();
        self.store.splice(0, 0, &items);
    }

    fn activate_position(self: &Rc<Self>, position: u32) {
        if let Some(object) = self
            .selection
            .item(position)
            .and_downcast::<glib::BoxedAnyObject>()
        {
            self.activate(&object.borrow::<Entry>().path);
        }
    }

    fn activate(self: &Rc<Self>, path: &Path) {
        if path.is_dir() {
            self.visit(path.to_owned());
        } else if !path.is_file() {
            self.message
                .set_text("This item is unavailable or is not a regular file");
        } else if path
            .file_name()
            .and_then(crate::archive_name::split)
            .is_some()
        {
            self.extract_archive(path.to_owned());
        } else if let Some(kind) = preview::kind(path) {
            self.title
                .set_text(&path.file_name().unwrap_or_default().to_string_lossy());
            self.image_path
                .replace((kind == Kind::Photo).then(|| path.to_owned()));
            self.previous_photo.set_visible(kind == Kind::Photo);
            self.next_photo.set_visible(kind == Kind::Photo);
            self.preview.show(path, kind);
            self.stack.set_visible_child_name("preview");
        } else {
            let (content_type, _) = gio::content_type_guess(Some(path), None);
            if ["image/", "video/", "audio/"]
                .iter()
                .any(|prefix| content_type.starts_with(prefix))
            {
                self.message
                    .set_text("This media format is not supported by the sandboxed decoder");
                return;
            }
            let file = gio::File::for_path(path);
            if let Err(error) =
                gio::AppInfo::launch_default_for_uri(&file.uri(), gio::AppLaunchContext::NONE)
            {
                self.message.set_text(&error.to_string());
            }
        }
    }

    fn extract_archive(self: &Rc<Self>, path: PathBuf) {
        if self.transferring.replace(true) {
            return;
        }
        let directory = self.current();
        self.message.set_text("Extracting…");
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = crate::archive::extract(&path, &directory);
            let _ = sender.send((directory, result));
        });

        let weak = Rc::downgrade(self);
        glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
            let Some(browser) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            match receiver.try_recv() {
                Ok((directory, result)) => {
                    if browser.current() == directory {
                        browser.refresh();
                    }
                    if let Err(error) = result {
                        browser
                            .message
                            .set_text(&format!("Extraction failed: {error}"));
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    browser.message.set_text("Extraction interrupted");
                }
            }
            browser.transferring.set(false);
            glib::ControlFlow::Break
        });
    }

    fn close_preview(&self) {
        self.preview.stop();
        self.image_path.replace(None);
        self.stack.set_visible_child_name("files");
    }

    fn adjacent_photo(self: &Rc<Self>, delta: isize) {
        let images: Vec<_> = self
            .store
            .iter::<glib::BoxedAnyObject>()
            .filter_map(Result::ok)
            .filter_map(|object| {
                let entry = object.borrow::<Entry>();
                (!entry.directory && preview::kind(&entry.path) == Some(Kind::Photo))
                    .then(|| entry.path.clone())
            })
            .collect();
        let index = self
            .image_path
            .borrow()
            .as_ref()
            .and_then(|path| images.iter().position(|other| other == path));
        if let Some(path) = index
            .and_then(|index| index.checked_add_signed(delta))
            .and_then(|index| images.get(index))
        {
            self.activate(path);
        }
    }

    fn selected(&self) -> Option<Entry> {
        self.selection
            .selected_item()
            .and_downcast::<glib::BoxedAnyObject>()
            .map(|object| object.borrow::<Entry>().clone())
    }

    fn stage(&self, cut: bool) {
        if self.stack.visible_child_name().as_deref() != Some("files") || self.transferring.get() {
            return;
        }
        if let Some(item) = self.selected() {
            self.clipboard.replace(Some((item.path, cut)));
            self.message.set_text(if cut {
                "Ready to move the selected item"
            } else {
                "Ready to copy the selected item"
            });
        }
    }

    fn paste(self: &Rc<Self>) {
        if self.stack.visible_child_name().as_deref() != Some("files") || self.transferring.get() {
            return;
        }
        let Some((source, cut)) = self.clipboard.borrow().clone() else {
            return;
        };
        self.transfer_items(vec![source], self.current(), cut, cut);
    }

    fn transfer_items(
        self: &Rc<Self>,
        sources: Vec<PathBuf>,
        directory: PathBuf,
        cut: bool,
        clear_clipboard: bool,
    ) -> bool {
        if self.transferring.get() || sources.is_empty() {
            return false;
        }
        self.transferring.set(true);
        self.message
            .set_text(if cut { "Moving…" } else { "Copying…" });
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut failures = Vec::new();
            for source in sources {
                if let Err(error) = crate::transfer::transfer(&source, &directory, cut) {
                    let name = source.file_name().unwrap_or_default().to_string_lossy();
                    failures.push(format!("{name}: {error}"));
                }
            }
            let _ = sender.send(failures);
        });
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
            let Some(browser) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            match receiver.try_recv() {
                Ok(failures) => {
                    if clear_clipboard && failures.is_empty() {
                        browser.clipboard.replace(None);
                    }
                    browser.refresh();
                    if !failures.is_empty() {
                        browser.message.set_text(&failures.join("\n"));
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    browser.message.set_text("File operation interrupted")
                }
            }
            browser.transferring.set(false);
            glib::ControlFlow::Break
        });
        true
    }

    fn edit_name(self: &Rc<Self>, rename: bool) {
        if self.stack.visible_child_name().as_deref() != Some("files") {
            return;
        }
        let item = if rename {
            let Some(item) = self.selected() else { return };
            Some(item)
        } else {
            None
        };
        let dialog = gtk::Dialog::builder()
            .title(if rename { "Rename" } else { "New Folder" })
            .transient_for(&self.window)
            .modal(true)
            .build();
        dialog.add_button("Cancel", gtk::ResponseType::Cancel);
        dialog.add_button(
            if rename { "Rename" } else { "Create" },
            gtk::ResponseType::Accept,
        );
        dialog.set_default_response(gtk::ResponseType::Accept);
        let entry = gtk::Entry::builder()
            .placeholder_text("Name")
            .activates_default(true)
            .build();
        if let Some(item) = &item {
            entry.set_text(&item.name);
        }
        let feedback = gtk::Label::new(None);
        let area = dialog.content_area();
        area.set_spacing(8);
        area.set_margin_top(12);
        area.set_margin_bottom(12);
        area.set_margin_start(16);
        area.set_margin_end(16);
        area.append(&entry);
        area.append(&feedback);
        let weak = Rc::downgrade(self);
        let directory = self.current();
        dialog.connect_response(move |dialog, response| {
            if response == gtk::ResponseType::Accept {
                let text = entry.text();
                let name = text.as_str();
                if name.trim().is_empty() || matches!(name, "." | "..") || name.contains('/') {
                    feedback.set_text("Enter a single file or folder name");
                    return;
                }
                let destination = directory.join(name);
                if let Some(item) = &item {
                    if item.path == destination {
                        dialog.close();
                        return;
                    }
                    let source = gio::File::for_path(&item.path);
                    if let Err(error) = source.set_display_name(name, gio::Cancellable::NONE) {
                        feedback.set_text(&error.to_string());
                        return;
                    }
                } else if let Err(error) = fs::create_dir(destination) {
                    feedback.set_text(&error.to_string());
                    return;
                }
                if let Some(browser) = weak.upgrade() {
                    browser.refresh();
                }
            }
            dialog.close();
        });
        dialog.present();
    }

    fn trash(self: &Rc<Self>) {
        if self.stack.visible_child_name().as_deref() != Some("files") {
            return;
        }
        let Some(item) = self.selected() else { return };
        let dialog = gtk::MessageDialog::builder()
            .transient_for(&self.window)
            .modal(true)
            .text(format!("Move “{}” to Trash?", item.name))
            .build();
        dialog.add_button("Cancel", gtk::ResponseType::Cancel);
        dialog.add_button("Move to Trash", gtk::ResponseType::Accept);
        dialog.set_default_response(gtk::ResponseType::Cancel);
        let weak = Rc::downgrade(self);
        dialog.connect_response(move |dialog, response| {
            if response == gtk::ResponseType::Accept
                && let Some(browser) = weak.upgrade()
            {
                match gio::File::for_path(&item.path).trash(gio::Cancellable::NONE) {
                    Ok(()) => browser.refresh(),
                    Err(error) => browser.message.set_text(&error.to_string()),
                }
            }
            dialog.close();
        });
        dialog.present();
    }
}

fn places(home: &Path) -> Vec<(&'static str, &'static str, PathBuf)> {
    let mut places = vec![("Home", "user-home-symbolic", home.to_owned())];
    for (name, icon, directory) in [
        (
            "Documents",
            "folder-documents-symbolic",
            glib::UserDirectory::Documents,
        ),
        (
            "Downloads",
            "folder-download-symbolic",
            glib::UserDirectory::Downloads,
        ),
        (
            "Pictures",
            "folder-pictures-symbolic",
            glib::UserDirectory::Pictures,
        ),
        ("Music", "folder-music-symbolic", glib::UserDirectory::Music),
        (
            "Videos",
            "folder-videos-symbolic",
            glib::UserDirectory::Videos,
        ),
    ] {
        if let Some(path) =
            glib::user_special_dir(directory).filter(|path| path.is_dir() && path != home)
        {
            places.push((name, icon, path));
        }
    }
    places.push(("File System", "drive-harddisk-symbolic", PathBuf::from("/")));
    places
}

type DragBrowser = Rc<RefCell<std::rc::Weak<Browser>>>;

fn add_drop_target(
    widget: &impl IsA<gtk::Widget>,
    browser: &DragBrowser,
    destination: impl Fn(&Browser) -> Option<PathBuf> + 'static,
) {
    let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    widget.add_css_class("finder-drop-target");
    let destination = Rc::new(destination);
    let resolve = destination.clone();
    let owner = browser.clone();
    target.connect_accept(move |target, drop| {
        let incoming = drop.formats();
        (incoming.contain_mime_type("text/uri-list")
            || target
                .formats()
                .is_some_and(|formats| formats.match_(&incoming)))
            && drop.actions().contains(gdk::DragAction::COPY)
            && owner
                .borrow()
                .upgrade()
                .is_some_and(|browser| !browser.transferring.get() && resolve(&browser).is_some())
    });
    let owner = browser.clone();
    target.connect_drop(move |target, value, _, _| {
        let Some(browser) = owner.borrow().upgrade() else {
            return false;
        };
        let Some(directory) = destination(&browser) else {
            return false;
        };
        let Ok(files) = value.get::<gdk::FileList>() else {
            return false;
        };
        let Some(sources) = files
            .files()
            .iter()
            .map(gio::File::path)
            .collect::<Option<Vec<_>>>()
        else {
            browser
                .message
                .set_text("Only local files can be copied here");
            return false;
        };
        let canonical_directory = directory
            .canonicalize()
            .unwrap_or_else(|_| directory.clone());
        let sources = sources
            .into_iter()
            .filter(|source| {
                let same_parent = source.parent().is_some_and(|parent| {
                    parent == directory
                        || parent
                            .canonicalize()
                            .is_ok_and(|path| path == canonical_directory)
                });
                let on_itself = source == &directory
                    || (source.is_dir()
                        && source
                            .canonicalize()
                            .is_ok_and(|path| path == canonical_directory));
                !same_parent && !on_itself
            })
            .collect::<Vec<_>>();
        if sources.is_empty() {
            return false;
        }
        // Use COPY on the Wayland wire. This window takes responsibility for
        // its own moves and only deletes a source after the transfer succeeds.
        let active = browser.active_drag.borrow();
        let cut = active.as_ref().is_some_and(|drag| {
            sources.as_slice() == std::slice::from_ref(&drag.path)
                && !drag.copy_at_start
                && !control_held(target, drag.source.drag().as_ref())
        });
        browser.transfer_items(sources, directory, cut, false)
    });
    widget.add_controller(target);
}

fn control_held(controller: &impl IsA<gtk::EventController>, drag: Option<&gdk::Drag>) -> bool {
    let state = controller.current_event_state();
    let keyboard = drag.and_then(|drag| drag.device().seat().keyboard());
    state.contains(gdk::ModifierType::CONTROL_MASK)
        || keyboard.is_some_and(|keyboard| {
            keyboard
                .modifier_state()
                .contains(gdk::ModifierType::CONTROL_MASK)
        })
}

type MenuSection = &'static [(&'static str, &'static str, &'static str)];

fn context_menu(
    widget: &impl IsA<gtk::Widget>,
    sections: &'static [MenuSection],
    prepare: impl Fn(&gtk::Widget, f64, f64) -> bool + 'static,
) {
    let click = gtk::GestureClick::new();
    click.set_button(gdk::BUTTON_SECONDARY);
    click.connect_pressed(move |gesture, _, x, y| {
        let Some(widget) = gesture.widget() else {
            return;
        };
        if !prepare(&widget, x, y) {
            return;
        }
        gesture.set_state(gtk::EventSequenceState::Claimed);
        let menu = gtk::Popover::builder()
            .has_arrow(false)
            .position(gtk::PositionType::Right)
            .valign(gtk::Align::Start)
            .build();
        menu.add_css_class("finder-context-menu");
        let items = gtk::Box::new(gtk::Orientation::Vertical, 2);
        for (index, section) in sections.iter().enumerate() {
            if index > 0 {
                items.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            }
            for (label, action, icon) in *section {
                let item = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                item.append(&gtk::Image::from_icon_name(icon));
                item.append(&gtk::Label::new(Some(label)));
                let button = gtk::Button::builder()
                    .action_name(*action)
                    .child(&item)
                    .build();
                let weak = menu.downgrade();
                button.connect_clicked(move |_| {
                    if let Some(menu) = weak.upgrade() {
                        menu.popdown();
                    }
                });
                items.append(&button);
            }
        }
        menu.set_child(Some(&items));
        menu.set_parent(&widget);
        menu.set_offset(16, 18);
        menu.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        let had_tooltip = widget.has_tooltip();
        widget.set_has_tooltip(false);
        menu.connect_closed(move |menu| {
            let menu = menu.clone();
            glib::idle_add_local_once(move || {
                if had_tooltip && let Some(parent) = menu.parent() {
                    parent.set_has_tooltip(true);
                }
                menu.unparent();
            });
        });
        menu.popup();
    });
    widget.add_controller(click);
}

fn factory(grid: bool, browser: &DragBrowser) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    let browser = browser.clone();
    factory.connect_setup(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let row = gtk::Box::new(
            if grid {
                gtk::Orientation::Vertical
            } else {
                gtk::Orientation::Horizontal
            },
            8,
        );
        row.add_css_class("file-item");
        let icon = gtk::Image::new();
        icon.set_pixel_size(if grid { 48 } else { 24 });
        let name = gtk::Label::builder()
            .xalign(if grid { 0.5 } else { 0.0 })
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(if grid { 17 } else { 80 })
            .build();
        row.append(&icon);
        row.append(&name);
        let source = gtk::DragSource::builder()
            .actions(gdk::DragAction::COPY)
            .build();
        let weak_item = item.downgrade();
        source.connect_prepare(move |_, _, _| {
            let object = weak_item
                .upgrade()?
                .item()?
                .downcast::<glib::BoxedAnyObject>()
                .ok()?;
            let file = gio::File::for_path(&object.borrow::<Entry>().path);
            Some(gdk::ContentProvider::for_value(
                &gdk::FileList::from_array(&[file]).to_value(),
            ))
        });
        let weak_item = item.downgrade();
        let owner = browser.clone();
        source.connect_drag_begin(move |source, drag| {
            let Some(object) = weak_item
                .upgrade()
                .and_then(|item| item.item())
                .and_downcast::<glib::BoxedAnyObject>()
            else {
                return;
            };
            let entry = object.borrow::<Entry>();
            if let Some(browser) = owner.borrow().upgrade() {
                browser.active_drag.replace(Some(ActiveDrag {
                    source: source.clone(),
                    path: entry.path.clone(),
                    copy_at_start: control_held(source, Some(drag)),
                }));
            }
            let card = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            card.add_css_class("finder-drag-preview");
            let icon = gtk::Image::from_icon_name(if entry.directory {
                "folder-symbolic"
            } else {
                "text-x-generic-symbolic"
            });
            icon.set_pixel_size(20);
            let label = gtk::Label::builder()
                .label(&entry.name)
                .max_width_chars(30)
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .build();
            card.append(&icon);
            card.append(&label);
            gtk::DragIcon::for_drag(drag).set_child(Some(&card));
        });
        let owner = browser.clone();
        source.connect_drag_end(move |_, _, _| {
            if let Some(browser) = owner.borrow().upgrade() {
                browser.active_drag.take();
            }
        });
        row.add_controller(source);
        let weak_item = item.downgrade();
        let owner = browser.clone();
        context_menu(
            &row,
            &[
                &[("Open", "win.open-item", "document-open-symbolic")],
                &[
                    ("Cut", "win.cut", "edit-cut-symbolic"),
                    ("Copy", "win.copy", "edit-copy-symbolic"),
                    ("Rename", "win.rename", "document-edit-symbolic"),
                ],
                &[("Move to Trash", "win.trash", "user-trash-symbolic")],
            ],
            move |_, _, _| {
                let Some(browser) = owner.borrow().upgrade() else {
                    return false;
                };
                let Some(item) = weak_item.upgrade() else {
                    return false;
                };
                browser.selection.set_selected(item.position());
                browser.selected().is_some()
            },
        );
        let weak_item = item.downgrade();
        add_drop_target(&row, &browser, move |_| {
            let object = weak_item
                .upgrade()?
                .item()?
                .downcast::<glib::BoxedAnyObject>()
                .ok()?;
            let entry = object.borrow::<Entry>();
            entry.directory.then(|| entry.path.clone())
        });
        item.set_child(Some(&row));
    });
    factory.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let object = item.item().and_downcast::<glib::BoxedAnyObject>().unwrap();
        let entry = object.borrow::<Entry>();
        let row = item.child().and_downcast::<gtk::Box>().unwrap();
        let icon = row.first_child().and_downcast::<gtk::Image>().unwrap();
        let name = row.last_child().and_downcast::<gtk::Label>().unwrap();
        icon.set_from_gicon(&entry.icon);
        name.set_text(&entry.name);
        row.set_tooltip_text(Some(&entry.name));
    });
    factory
}

fn button(icon: &str, tip: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tip)
        .build()
}

fn connect(browser: &Rc<Browser>, button: &gtk::Button, callback: impl Fn(&Rc<Browser>) + 'static) {
    let weak = Rc::downgrade(browser);
    button.connect_clicked(move |_| {
        if let Some(browser) = weak.upgrade() {
            callback(&browser);
        }
    });
}

fn bind(
    app: &gtk::Application,
    browser: &Rc<Browser>,
    name: &str,
    shortcuts: &[&str],
    callback: impl Fn(&Rc<Browser>) + 'static,
) {
    let action = gio::SimpleAction::new(name, None);
    let weak = Rc::downgrade(browser);
    action.connect_activate(move |_, _| {
        if let Some(browser) = weak.upgrade() {
            callback(&browser);
        }
    });
    browser.window.add_action(&action);
    app.set_accels_for_action(&format!("win.{name}"), shortcuts);
}

fn install_style() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let settings = gtk::Settings::for_display(&display);
    settings.set_property("gtk-icon-theme-name", "Adwaita");
    settings.set_property("gtk-application-prefer-dark-theme", true);
    let provider = gtk::CssProvider::new();
    provider.load_from_data(include_str!("../assets/style.css"));
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let path = glib::user_config_dir().join("sway-finder/style.css");
    if path.is_file() {
        let custom = gtk::CssProvider::new();
        custom.load_from_path(path);
        gtk::style_context_add_provider_for_display(
            &display,
            &custom,
            gtk::STYLE_PROVIDER_PRIORITY_USER,
        );
    }
}
