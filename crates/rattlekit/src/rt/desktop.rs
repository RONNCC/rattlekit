//! Native file dialogs and the clipboard (GTK, so Linux, where Rattle runs).
//!
//! GTK may only be used from the event loop's thread, and nothing here blocks
//! it: each question is put up there and its answer is handed to a callback.

use gtk::prelude::{Cast, FileChooserExt, NativeDialogExt, WidgetExt};

use crate::AppHandle;

/// What a file dialog is for.
pub(super) enum Pick {
    Open,
    Folder,
    /// Save under this suggested name.
    Save(String),
}

/// The app's window, so a dialog sits above it.
fn parent() -> Option<gtk::Window> {
    gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::Window>().ok())
        .find(WidgetExt::is_visible)
}

/// Shows a file dialog and calls `done` with the chosen path, or `""` when it
/// is cancelled. Returns `false` if the event loop is not running.
pub(super) fn pick(
    handle: &AppHandle,
    pick: Pick,
    done: impl FnOnce(String) + Send + 'static,
) -> bool {
    run(handle, move || {
        use gtk::FileChooserAction;
        let (title, action) = match &pick {
            Pick::Open => ("Open file", FileChooserAction::Open),
            Pick::Folder => ("Choose folder", FileChooserAction::SelectFolder),
            Pick::Save(_) => ("Save file", FileChooserAction::Save),
        };
        let dialog =
            gtk::FileChooserNative::new(Some(title), parent().as_ref(), action, None, None);
        dialog.set_modal(true);
        if let Pick::Save(name) = &pick {
            dialog.set_do_overwrite_confirmation(true);
            dialog.set_current_name(name);
        }
        // A native dialog is not owned by GTK: this holds it until it answers.
        let keep = std::cell::RefCell::new(Some(dialog.clone()));
        let done = std::cell::Cell::new(Some(done));
        dialog.connect_response(move |dialog, response| {
            let path = (response == gtk::ResponseType::Accept)
                .then(|| dialog.filename())
                .flatten()
                .map(text_of)
                .unwrap_or_default();
            if let Some(done) = done.take() {
                done(path);
            }
            dialog.destroy();
            keep.borrow_mut().take();
        });
        dialog.show();
    })
}

/// A path as text. One that is not UTF-8 cannot cross to Rattle intact, so it
/// counts as no choice rather than naming some other file.
fn text_of(path: std::path::PathBuf) -> String {
    path.into_os_string().into_string().unwrap_or_else(|path| {
        eprintln!("rattlekit: the chosen path is not valid UTF-8: {path:?}");
        String::new()
    })
}

/// Puts `text` on the clipboard.
pub(super) fn copy(handle: &AppHandle, text: String) -> bool {
    run(handle, move || {
        let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
        clipboard.set_text(&text);
        // Lets a clipboard manager keep it after the app exits.
        clipboard.store();
    })
}

/// Calls `done` with the clipboard's text, or `""` when it holds none.
pub(super) fn paste(handle: &AppHandle, done: impl FnOnce(String) + Send + 'static) -> bool {
    run(handle, move || {
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD)
            .request_text(move |_, text| done(text.unwrap_or_default().to_owned()));
    })
}

fn run(handle: &AppHandle, f: impl FnOnce() + Send + 'static) -> bool {
    match handle.run_on_main_thread(f) {
        Ok(()) => true,
        Err(error) => {
            eprintln!("rattlekit: {error}");
            false
        }
    }
}
