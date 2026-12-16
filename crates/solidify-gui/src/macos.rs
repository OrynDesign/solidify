// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! What a Mac needs that Windows and Linux do not (the reasons are in
//! `doc/design/macos-port-study.md`).
//!
//! * **Documents opened by the system.** Double-clicking an STL in Finder, "Open With",
//!   dropping a file on the Dock icon or `open -a Solidify model.stl` do not put the file
//!   in the program's arguments: they send it an Apple event (`odoc`), and `winit` 0.30
//!   passes nothing of it on. [`push`] and [`take`] are the inbox between that handler
//!   (`cocoa`, macOS only) and the window, which takes the paths at every frame like it
//!   takes the dropped ones. The inbox is plain Rust and tested everywhere.
//! * **The Dock icon.** eframe sets the Dock icon at run time from the icon it is given,
//!   64 x 64 pixels, which would replace the sharp icon of the `.app` bundle. Inside a
//!   bundle the window is given no icon ([`bundle_supplies_icon`]).
//! * **The shortcuts of the Mac** for what the menus offer (`App::mac_shortcuts`).
//!
//! `SOLIDIFY_NO_OPEN_EVENTS=1` keeps the program from installing the Apple event handler,
//! in case it ever gets in the way (the window still takes dropped files and the path on
//! the command line).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use eframe::egui;

/// A list of paths that one side adds to and the other empties.
pub struct Inbox(Mutex<Vec<PathBuf>>);

impl Inbox {
    pub const fn new() -> Self {
        Inbox(Mutex::new(Vec::new()))
    }

    fn put(&self, paths: impl IntoIterator<Item = PathBuf>) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(paths);
    }

    /// Everything that came in since the last call, oldest first.
    fn empty(&self) -> Vec<PathBuf> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Files the system asked the program to open and the window has not taken yet.
static OPENED: Inbox = Inbox::new();
/// The window's context, to wake it when a file arrives while it is idle.
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();

/// Remembers `paths` for the window and wakes it up.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn push(paths: impl IntoIterator<Item = PathBuf>) {
    OPENED.put(paths);
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

/// The files that came in since the last call, oldest first.
pub fn take() -> Vec<PathBuf> {
    OPENED.empty()
}

/// Called when the window exists: lets the inbox wake it, and on a Mac installs the
/// Apple event handler again, in case the system put its own back since the program
/// started.
pub fn attach(ctx: &egui::Context) {
    let _ = CONTEXT.set(ctx.clone());
    #[cfg(target_os = "macos")]
    cocoa::start();
}

/// Whether `exe` is the program of an application bundle: `Some.app/Contents/MacOS/<exe>`.
pub fn inside_app_bundle(exe: Option<&Path>) -> bool {
    let Some(macos) = exe.and_then(Path::parent) else {
        return false;
    };
    let is = |path: Option<&Path>, name: &str| {
        path.and_then(Path::file_name)
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
    };
    let contents = macos.parent();
    is(Some(macos), "MacOS")
        && is(contents, "Contents")
        && contents
            .and_then(Path::parent)
            .and_then(Path::extension)
            .is_some_and(|e| e.eq_ignore_ascii_case("app"))
}

/// Whether the icon of the running program comes from the bundle (so that the window
/// need not, and must not, set the Dock icon itself).
pub fn bundle_supplies_icon() -> bool {
    cfg!(target_os = "macos") && inside_app_bundle(std::env::current_exe().ok().as_deref())
}

#[cfg(target_os = "macos")]
mod cocoa {
    //! The Apple event handler. Nothing of it can be tried without a Mac: it is written
    //! from the documentation of AppKit and the sources of `objc2` and `winit`, compiles
    //! for both Mac targets, and has never run.
    //!
    //! The handler is an Objective-C object with one method that `NSAppleEventManager`
    //! calls for the "open documents" event of the core suite. It is installed twice:
    //! before `winit` creates the event loop (the application object is made first, so that
    //! the handlers AppKit puts in it are there to be replaced; `winit` 0.30 uses an
    //! application object that already exists) and again when the window exists. The
    //! event for a program started by a document is delivered right after launch.

    use std::cell::RefCell;
    use std::path::PathBuf;

    use objc2::rc::Retained;
    use objc2::runtime::NSObject;
    use objc2::{AnyThread as _, MainThreadMarker, define_class, msg_send, sel};
    use objc2_app_kit::{NSApplication, NSApplicationWillFinishLaunchingNotification};
    use objc2_foundation::{
        NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter,
    };

    /// The four-character code `aevt`: the core suite of Apple events.
    const CORE_SUITE: u32 = u32::from_be_bytes(*b"aevt");
    /// `odoc`: open documents.
    const OPEN_DOCUMENTS: u32 = u32::from_be_bytes(*b"odoc");
    /// `----`: the direct object of an event, here the list of files.
    const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

    define_class!(
        #[unsafe(super = NSObject)]
        #[name = "SolidifyOpenHandler"]
        struct OpenHandler;

        impl OpenHandler {
            #[unsafe(method(handleOpenDocuments:withReplyEvent:))]
            fn handle_open_documents(
                &self,
                event: &NSAppleEventDescriptor,
                _reply: &NSAppleEventDescriptor,
            ) {
                super::push(paths_of(event));
            }

            /// Posted by AppKit during the launch, before it sends the Apple events of the
            /// launch (the `odoc` of a document that started the program) and after it has made
            /// its own handlers: Apple's place for installing a handler of one's own.
            #[unsafe(method(applicationWillFinishLaunching:))]
            fn application_will_finish_launching(&self, _notification: &NSNotification) {
                install(self);
            }
        }
    );

    impl OpenHandler {
        fn new() -> Retained<Self> {
            let this = Self::alloc().set_ivars(());
            unsafe { msg_send![super(this), init] }
        }
    }

    thread_local! {
        /// The handler lives as long as the program: the manager does not keep it.
        static HANDLER: RefCell<Option<Retained<OpenHandler>>> = const { RefCell::new(None) };
    }

    /// The paths in the direct object of an "open documents" event.
    fn paths_of(event: &NSAppleEventDescriptor) -> Vec<PathBuf> {
        let list: Option<Retained<NSAppleEventDescriptor>> =
            unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
        let Some(list) = list else {
            return Vec::new();
        };
        let path_of = |item: &NSAppleEventDescriptor| {
            item.fileURLValue()
                .and_then(|url| url.path())
                .map(|path| PathBuf::from(path.to_string()))
        };
        // The files are the items of the list, counted from 1.
        let mut paths: Vec<PathBuf> = (1..=list.numberOfItems())
            .filter_map(|index| list.descriptorAtIndex(index))
            .filter_map(|item| path_of(&item))
            .collect();
        if paths.is_empty() {
            // A single file given as such, not as a list.
            paths.extend(path_of(&list));
        }
        paths
    }

    /// Makes `handler` the one that `NSAppleEventManager` calls for "open documents".
    fn install(handler: &OpenHandler) {
        let manager = NSAppleEventManager::sharedAppleEventManager();
        // SAFETY: the selector is the one `OpenHandler` defines, with the two arguments
        // `NSAppleEventManager` passes to a handler; the four-character codes are
        // `AEEventClass` and `AEEventID`, unsigned 32-bit numbers.
        let _: () = unsafe {
            msg_send![
                &*manager,
                setEventHandler: handler,
                andSelector: sel!(handleOpenDocuments:withReplyEvent:),
                forEventClass: CORE_SUITE,
                andEventID: OPEN_DOCUMENTS
            ]
        };
    }

    /// Installs the handler (again).
    pub fn start() {
        if std::env::var_os("SOLIDIFY_NO_OPEN_EVENTS").is_some() {
            return;
        }
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        // Makes the application object if it is not there yet (`winit` takes it as it is).
        let _app = NSApplication::sharedApplication(mtm);
        HANDLER.with(|slot| {
            let mut slot = slot.borrow_mut();
            let first = slot.is_none();
            let handler = slot.get_or_insert_with(OpenHandler::new);
            install(handler);
            if first {
                // And once more when AppKit says it is about to finish launching.
                // SAFETY: the selector is the one `OpenHandler` defines for a notification;
                // the centre does not keep the observer, which `HANDLER` does.
                unsafe {
                    NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                        handler,
                        sel!(applicationWillFinishLaunching:),
                        Some(NSApplicationWillFinishLaunchingNotification),
                        None,
                    );
                }
            }
        });
    }
}

/// Called before the window is made: a Mac must be able to take a document from the
/// system from the first moment.
#[cfg(target_os = "macos")]
pub fn start() {
    cocoa::start();
}

#[cfg(target_os = "macos")]
impl crate::app::App {
    /// The shortcuts of the Mac for what the menus offer: Cmd+O imports a model, Cmd+W
    /// closes the window and Cmd+M minimises it. (Cmd+Q, Cmd+H and Cmd+Option+H are in the
    /// menu `winit` puts in the menu bar.) Nothing happens while a dialog is open.
    pub(crate) fn mac_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers, ViewportCommand};
        if self.dialog.is_some() {
            return;
        }
        let pressed = |key| {
            ctx.input_mut(|input| {
                input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, key))
            })
        };
        if pressed(Key::O) {
            self.pick_file(ctx);
        }
        if pressed(Key::M) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        if pressed(Key::W) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_the_system_opens_wait_in_the_inbox_in_order_until_the_window_takes_them() {
        // A box of its own: the one of the program is emptied by every frame the other
        // tests draw.
        let inbox = Inbox::new();
        assert!(inbox.empty().is_empty());
        inbox.put([PathBuf::from("/a/one.stl")]);
        inbox.put([PathBuf::from("/a/two.stl"), PathBuf::from("/b/three.stl")]);
        assert_eq!(
            inbox.empty(),
            [
                PathBuf::from("/a/one.stl"),
                PathBuf::from("/a/two.stl"),
                PathBuf::from("/b/three.stl")
            ]
        );
        assert!(inbox.empty().is_empty());
    }

    #[test]
    fn a_program_inside_an_app_bundle_is_told_from_one_that_is_not() {
        let inside = |path: &str| inside_app_bundle(Some(Path::new(path)));
        assert!(inside("/Applications/Solidify.app/Contents/MacOS/Solidify"));
        assert!(inside(
            "/Users/me/My Apps/Solidify.app/Contents/MacOS/Solidify"
        ));
        assert!(inside("/x/Solidify.APP/Contents/macos/Solidify"));
        // A build folder, a program next to a bundle, a file of the bundle that is not
        // the program, and a folder that only looks like one.
        assert!(!inside("/Users/me/Solidify/target/debug/solidify-gui"));
        assert!(!inside("/Applications/Solidify.app/solidify-gui"));
        assert!(!inside(
            "/Applications/Solidify.app/Contents/Resources/solidify-gui"
        ));
        assert!(!inside("/Applications/Solidify/Contents/MacOS/Solidify"));
        assert!(!inside("solidify-gui"));
        assert!(!inside_app_bundle(None));
        // Only a Mac asks the bundle for the icon.
        assert!(!bundle_supplies_icon() || cfg!(target_os = "macos"));
    }

    /// Reads the elements of an `.icns` file: (type, data), after checking the header.
    fn icns_elements(file: &[u8]) -> Vec<(String, &[u8])> {
        assert_eq!(&file[..4], b"icns");
        let be = |bytes: &[u8]| u32::from_be_bytes(bytes.try_into().unwrap()) as usize;
        assert_eq!(be(&file[4..8]), file.len(), "the length in the header");
        let mut elements = Vec::new();
        let mut at = 8;
        while at < file.len() {
            let length = be(&file[at + 4..at + 8]);
            assert!(
                length >= 8 && at + length <= file.len(),
                "an element at {at}"
            );
            let kind = String::from_utf8(file[at..at + 4].to_vec()).unwrap();
            elements.push((kind, &file[at + 8..at + length]));
            at += length;
        }
        elements
    }

    #[test]
    fn the_icon_of_the_bundle_has_every_size_a_retina_screen_asks_for() {
        let file = include_bytes!("../assets/icons/solidify.icns");
        let elements = icns_elements(file);
        // (type, pixels): the sizes of the Dock, Finder and the app switcher.
        let wanted = [
            ("icp4", 16),
            ("icp5", 32),
            ("icp6", 64),
            ("ic07", 128),
            ("ic08", 256),
            ("ic09", 512),
            ("ic10", 1024),
            ("ic11", 32),
            ("ic12", 64),
            ("ic13", 256),
            ("ic14", 512),
        ];
        for (kind, pixels) in wanted {
            let (_, png) = elements
                .iter()
                .find(|(k, _)| k == kind)
                .unwrap_or_else(|| panic!("no {kind} element"));
            assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "{kind} is a PNG");
            // The first chunk is IHDR: width and height follow its name.
            assert_eq!(&png[12..16], b"IHDR");
            let size = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
            assert_eq!((size(16), size(20)), (pixels, pixels), "{kind}");
        }
        assert_eq!(elements.len(), wanted.len(), "no other element");
    }

    /// What `scripts/make_macos_bundle.py` writes into `Contents/Info.plist`. A checkout on
    /// Windows may end the lines with CRLF, and the tests look for `\n`.
    fn info_plist() -> &'static str {
        static PLIST: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        PLIST.get_or_init(|| include_str!("../assets/macos/Info.plist.in").replace("\r\n", "\n"))
    }

    #[test]
    fn the_info_plist_names_the_program_the_icon_and_the_version_to_fill_in() {
        let plist = info_plist();
        for needle in [
            "<key>CFBundleExecutable</key>\n\t<string>Solidify</string>",
            "<key>CFBundleIconFile</key>\n\t<string>solidify</string>",
            "<key>CFBundlePackageType</key>\n\t<string>APPL</string>",
            "<key>NSHighResolutionCapable</key>\n\t<true/>",
            "<key>LSMinimumSystemVersion</key>\n\t<string>11.0</string>",
            "<key>CFBundleShortVersionString</key>\n\t<string>@VERSION@</string>",
        ] {
            assert!(plist.contains(needle), "{needle:?}");
        }
    }

    /// The strings of the array that follows `key` in `text` (the first one).
    fn strings_after<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
        let Some(start) = text.find(&format!("<key>{key}</key>")) else {
            return Vec::new();
        };
        let array = &text[start..];
        let array = &array[..array.find("</array>").unwrap()];
        array
            .split("<string>")
            .skip(1)
            .map(|piece| piece.split("</string>").next().unwrap())
            .collect()
    }

    /// What one `CFBundleDocumentTypes` entry says: its name, its role, its rank, its
    /// content types and its extensions.
    struct DocumentType<'a> {
        name: &'a str,
        role: &'a str,
        rank: &'a str,
        content_types: Vec<&'a str>,
        extensions: Vec<&'a str>,
    }

    /// The string that follows `key` in `text`.
    fn string_after<'a>(text: &'a str, key: &str) -> &'a str {
        let at = text.find(&format!("<key>{key}</key>")).unwrap();
        let rest = &text[at..];
        let from = rest.find("<string>").unwrap() + "<string>".len();
        &rest[from..from + rest[from..].find("</string>").unwrap()]
    }

    fn document_types(plist: &str) -> Vec<DocumentType<'_>> {
        let types = &plist[plist.find("<key>CFBundleDocumentTypes</key>").unwrap()..];
        types
            .split("<dict>")
            .skip(1)
            .map(|entry| DocumentType {
                name: string_after(entry, "CFBundleTypeName"),
                role: string_after(entry, "CFBundleTypeRole"),
                rank: string_after(entry, "LSHandlerRank"),
                content_types: strings_after(entry, "LSItemContentTypes"),
                extensions: strings_after(entry, "CFBundleTypeExtensions"),
            })
            .collect()
    }

    #[test]
    fn every_input_format_is_a_document_type_of_the_bundle_and_nothing_else_is() {
        let plist = info_plist();
        let declared = document_types(plist);
        // The `match` has no wildcard: a new format does not compile until it is named
        // here, and then its type has to be in `Info.plist.in`, or Finder does not offer
        // Solidify for its files.
        for &format in solidify_core::InputFormat::ALL {
            let (name, content_type): (&str, Option<&str>) = match format {
                solidify_core::InputFormat::Stl => (
                    "STL model",
                    Some("public.standard-tesselated-geometry-format"),
                ),
                solidify_core::InputFormat::ThreeMf => ("3MF model", None),
                solidify_core::InputFormat::Obj => ("OBJ model", None),
                solidify_core::InputFormat::Ply => ("PLY model", None),
            };
            let document = declared
                .iter()
                .find(|d| d.name == name)
                .unwrap_or_else(|| panic!("{format}: no document type {name:?} in Info.plist.in"));
            let mut extensions: Vec<&str> = format.extensions().to_vec();
            extensions.sort_unstable();
            let mut written = document.extensions.clone();
            written.sort_unstable();
            assert_eq!(written, extensions, "{format}");
            assert_eq!(
                document.content_types,
                content_type.into_iter().collect::<Vec<_>>()
            );
            // Offered in "Open With", never taking the files over.
            assert_eq!(
                (document.role, document.rank),
                ("Viewer", "Alternate"),
                "{format}"
            );
        }
        // No type of a format the program no longer reads.
        assert_eq!(declared.len(), solidify_core::InputFormat::ALL.len());
    }

    #[test]
    fn the_extensions_of_the_bundle_are_the_ones_the_window_accepts() {
        // The window decides by the extension, in any case: what `Info.plist.in`
        // declares is what `classify` takes (and the other way round).
        let plist = info_plist();
        for document in document_types(plist) {
            for extension in document.extensions {
                for name in [
                    format!("part.{extension}"),
                    format!("PART.{extension}").to_uppercase(),
                ] {
                    assert!(
                        matches!(
                            crate::drop::classify(Path::new(&name)),
                            crate::drop::DropKind::Input(_)
                        ),
                        "{name}"
                    );
                }
            }
        }
    }
}
