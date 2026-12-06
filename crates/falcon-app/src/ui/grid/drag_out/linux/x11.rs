//! An XDND copy source for Falcon's winit window.
//!
//! A separate connection serves the drag selection and observes the pointer.
//! winit keeps its existing pointer grab until the user releases the button.
//! Protocol reference: <https://www.freedesktop.org/specifications/xdnd/>.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _,
    CreateWindowAux, EventMask, KeyButMask, Mapping, PropMode, SELECTION_NOTIFY_EVENT,
    SelectionNotifyEvent, SelectionRequestEvent, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME, NONE};

mod preview;
mod release;

const VERSION: u32 = 5;
const FRAME_INTERVAL: Duration = Duration::from_millis(16);
const STATUS_TIMEOUT: Duration = Duration::from_millis(600);
const FINISH_TIMEOUT: Duration = Duration::from_secs(3);
const ESCAPE: u32 = 0xff1b;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Position = (i16, i16);

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        XdndAware, XdndProxy, XdndSelection, XdndActionList, XdndActionCopy,
        XdndEnter, XdndPosition, XdndStatus, XdndLeave, XdndDrop, XdndFinished,
        TARGETS, TIMESTAMP, uri_list: b"text/uri-list",
    }
}

pub(super) fn supported() -> bool {
    static RECORD_SUPPORTED: OnceLock<bool> = OnceLock::new();
    *RECORD_SUPPORTED.get_or_init(release::supported)
}

pub(super) fn start(
    origin: Window,
    files: Vec<PathBuf>,
    image: Vec<u8>,
    completed: impl Fn(bool) + Send + 'static,
) -> std::result::Result<(), String> {
    let uris = file_uris(&files).ok_or("File drag-out needs absolute file paths")?;
    thread::Builder::new()
        .name("falcon-x11-file-drag".into())
        .spawn(move || {
            if let Err(error) = Drag::new(origin, uris, &image).and_then(|mut drag| drag.run()) {
                crate::errlog::error(&format!("Could not drag files on X11: {error}"));
            }
            completed(false);
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn file_uris(files: &[PathBuf]) -> Option<Vec<u8>> {
    if files.is_empty() {
        return None;
    }
    let mut list = Vec::new();
    for file in files {
        if !file.is_absolute() {
            return None;
        }
        list.extend_from_slice(crate::open_with::file_uri(file).as_bytes());
        list.extend_from_slice(b"\r\n");
    }
    Some(list)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    window: Window,
    destination: Window,
    version: u32,
}

impl Target {
    fn responds_as(self, sender: Window) -> bool {
        self.window == sender || self.destination == sender
    }
}

#[derive(Default)]
struct PendingPositions(Vec<Target>);

impl PendingPositions {
    fn awaits(&self, target: Target) -> bool {
        self.0.iter().any(|pending| {
            pending.responds_as(target.window) || pending.responds_as(target.destination)
        })
    }

    fn begin(&mut self, target: Target) -> bool {
        if self.awaits(target) {
            return false;
        }
        self.0.push(target);
        true
    }

    fn finish(&mut self, sender: Window) -> Option<Target> {
        let index = self
            .0
            .iter()
            .position(|target| target.responds_as(sender))?;
        Some(self.0.swap_remove(index))
    }
}

struct Hover {
    target: Target,
    position: Option<Position>,
    accepted: bool,
}

struct Drag {
    conn: RustConnection,
    origin: Window,
    root: Window,
    source: Window,
    atoms: Atoms,
    time: u32,
    uris: Vec<u8>,
    escape: Option<u8>,
    preview: Option<preview::Icon>,
    pending: PendingPositions,
}

impl Drag {
    fn new(origin: Window, uris: Vec<u8>, image: &[u8]) -> Result<Self> {
        let (conn, _) = x11rb::connect(None)?;
        let root = conn.get_geometry(origin)?.reply()?.root;
        let atoms = Atoms::new(&conn)?.reply()?;
        if uris.len() > conn.maximum_request_bytes().saturating_sub(32) {
            return Err("Too many file paths for one X11 drag".into());
        }
        let source = conn.generate_id()?;
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            source,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?
        .check()?;
        conn.change_window_attributes(
            origin,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
        )?
        .check()?;
        conn.change_property32(
            PropMode::REPLACE,
            source,
            atoms.XdndActionList,
            AtomEnum::ATOM,
            &[atoms.XdndActionCopy],
        )?
        .check()?;
        let time = loop {
            if let Event::PropertyNotify(event) = conn.wait_for_event()?
                && event.window == source
                && event.atom == atoms.XdndActionList
            {
                break event.time;
            }
        };
        let escape = keycode(&conn, ESCAPE);
        let preview = preview::create(&conn, root, image).ok();
        Ok(Self {
            conn,
            origin,
            root,
            source,
            atoms,
            time,
            uris,
            escape,
            preview,
            pending: PendingPositions::default(),
        })
    }

    fn run(&mut self) -> Result<()> {
        let monitor = release::Monitor::start(&self.conn, self.root)?;
        let result = monitor
            .wait_ready()
            .and_then(|()| self.run_recorded(&monitor));
        monitor.stop(&self.conn);
        result
    }

    fn run_recorded(&mut self, monitor: &release::Monitor) -> Result<()> {
        let initial = self.conn.query_pointer(self.root)?.reply()?;
        if !initial.same_screen || !initial.mask.contains(KeyButMask::BUTTON1) {
            return Ok(());
        }
        self.conn
            .set_selection_owner(self.source, self.atoms.XdndSelection, self.time)?
            .check()?;
        if self
            .conn
            .get_selection_owner(self.atoms.XdndSelection)?
            .reply()?
            .owner
            != self.source
        {
            return Ok(());
        }
        let mut hover = None;
        let mut release_deadline = None;
        loop {
            if !self.events(hover.as_mut(), None)? || self.escape_pressed()? {
                self.leave(hover.as_ref());
                break;
            }
            match monitor.poll() {
                release::Outcome::Released(point) => {
                    preview::hide(&self.conn, self.preview.take());
                    return self.release(hover, point);
                }
                release::Outcome::Canceled => {
                    self.leave(hover.as_ref());
                    break;
                }
                release::Outcome::Waiting => {}
            }
            if let Some(deadline) = release_deadline {
                if Instant::now() >= deadline {
                    self.leave(hover.as_ref());
                    break;
                }
                thread::sleep(FRAME_INTERVAL);
                continue;
            }
            let pointer = self.conn.query_pointer(self.root)?.reply()?;
            if !pointer.same_screen {
                self.leave(hover.as_ref());
                break;
            }
            if !pointer.mask.contains(KeyButMask::BUTTON1) {
                release_deadline = Some(Instant::now() + STATUS_TIMEOUT);
                continue;
            }
            let point = (pointer.root_x, pointer.root_y);
            let target = self.target_at(pointer.child, point);
            if hover.as_ref().map(|hover: &Hover| hover.target) != target {
                self.leave(hover.as_ref());
                hover = target.map(|target| self.enter(target));
            }
            preview::move_to(&self.conn, &mut self.preview, point);
            if let Some(hover) = &mut hover {
                self.position(hover, point);
            }
            self.conn.flush()?;
            thread::sleep(FRAME_INTERVAL);
        }
        Ok(())
    }

    fn child_at(&self, parent: Window, point: Position) -> Window {
        self.conn
            .translate_coordinates(self.root, parent, point.0, point.1)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map_or(NONE, |reply| reply.child)
    }

    fn target_at(&self, mut window: Window, point: Position) -> Option<Target> {
        // Follow the pointer past window-manager frames and toolkit children.
        for _ in 0..32 {
            if window == NONE
                || window == self.origin
                || self
                    .preview
                    .as_ref()
                    .is_some_and(|preview| preview.window == window)
            {
                return None;
            }
            let proxy = self.property(window, self.atoms.XdndProxy, AtomEnum::WINDOW);
            let destination = proxy
                .filter(|proxy| {
                    self.property(*proxy, self.atoms.XdndProxy, AtomEnum::WINDOW) == Some(*proxy)
                })
                .unwrap_or(window);
            if let Some(version) = self.property(destination, self.atoms.XdndAware, AtomEnum::ATOM)
                && version >= 3
            {
                return Some(Target {
                    window,
                    destination,
                    version: version.min(VERSION),
                });
            }
            window = self.child_at(window, point);
        }
        None
    }

    fn property(&self, window: Window, property: Atom, kind: AtomEnum) -> Option<u32> {
        self.conn
            .get_property(false, window, property, kind, 0, 1)
            .ok()?
            .reply()
            .ok()?
            .value32()?
            .next()
    }

    fn send(&self, target: Target, message: Atom, payload: [u32; 5]) {
        let event = ClientMessageEvent::new(32, target.window, message, payload);
        let _ = self
            .conn
            .send_event(false, target.destination, EventMask::NO_EVENT, event);
    }

    fn enter(&self, target: Target) -> Hover {
        self.send(
            target,
            self.atoms.XdndEnter,
            [self.source, target.version << 24, self.atoms.uri_list, 0, 0],
        );
        Hover {
            target,
            position: None,
            accepted: false,
        }
    }

    fn position(&mut self, hover: &mut Hover, point: Position) {
        // Status has only a sender ID. Keep one position outstanding per
        // window or proxy, even after the pointer leaves that target.
        if hover.position == Some(point) || !self.pending.begin(hover.target) {
            return;
        }
        let (x, y) = point;
        let coords = u32::from(x as u16) << 16 | u32::from(y as u16);
        self.send(
            hover.target,
            self.atoms.XdndPosition,
            [self.source, 0, coords, self.time, self.atoms.XdndActionCopy],
        );
        hover.position = Some(point);
        hover.accepted = false;
    }

    fn leave(&self, hover: Option<&Hover>) {
        if let Some(hover) = hover {
            self.send(
                hover.target,
                self.atoms.XdndLeave,
                [self.source, 0, 0, 0, 0],
            );
        }
        let _ = self.conn.flush();
    }

    fn release(&mut self, hover: Option<Hover>, point: Position) -> Result<()> {
        let Some(mut hover) = hover else {
            return Ok(());
        };
        let target = hover.target;
        if self.target_at(self.child_at(self.root, point), point) != Some(target) {
            self.leave(Some(&hover));
            return Ok(());
        }
        let deadline = Instant::now() + STATUS_TIMEOUT;
        loop {
            if !self.events(Some(&mut hover), None)? || self.escape_pressed()? {
                self.leave(Some(&hover));
                return Ok(());
            }
            if !self.pending.awaits(target) && hover.position == Some(point)
                || Instant::now() >= deadline
            {
                break;
            }
            self.position(&mut hover, point);
            self.conn.flush()?;
            thread::sleep(FRAME_INTERVAL);
        }
        if !self.pending.awaits(target) && hover.position == Some(point) && hover.accepted {
            self.send(
                target,
                self.atoms.XdndDrop,
                [self.source, 0, self.time, 0, 0],
            );
            self.conn.flush()?;
            let deadline = Instant::now() + FINISH_TIMEOUT;
            while Instant::now() < deadline && self.events(Some(&mut hover), Some(target))? {
                thread::sleep(FRAME_INTERVAL);
            }
        } else {
            self.leave(Some(&hover));
        }
        Ok(())
    }

    fn events(&mut self, mut hover: Option<&mut Hover>, dropped: Option<Target>) -> Result<bool> {
        while let Some(event) = self.conn.poll_for_event()? {
            match event {
                Event::SelectionRequest(request)
                    if request.owner == self.source
                        && request.selection == self.atoms.XdndSelection =>
                {
                    let current = request.time == CURRENT_TIME
                        || request.time.wrapping_sub(self.time) < (1 << 31);
                    if hover.is_some() && current {
                        self.offer(request);
                    } else {
                        self.notify(request, NONE);
                    }
                }
                Event::SelectionClear(event) if event.selection == self.atoms.XdndSelection => {
                    return Ok(false);
                }
                Event::DestroyNotify(event) if event.window == self.origin => return Ok(false),
                Event::XinputHierarchy(_) => return Ok(false),
                Event::MappingNotify(event) if event.request == Mapping::POINTER => {
                    return Ok(false);
                }
                Event::ClientMessage(event)
                    if event.window == self.source && event.format == 32 =>
                {
                    let [sender, flags, _, _, action] = event.data.as_data32();
                    if event.type_ == self.atoms.XdndStatus
                        && let Some(target) = self.pending.finish(sender)
                        && let Some(hover) = hover.as_deref_mut()
                        && hover.target == target
                        && hover.position.is_some()
                    {
                        hover.accepted = flags & 1 == 1 && action == self.atoms.XdndActionCopy;
                    }
                    if event.type_ == self.atoms.XdndFinished
                        && dropped.is_some_and(|target| target.responds_as(sender))
                    {
                        return Ok(false);
                    }
                }
                _ => {}
            }
        }
        Ok(true)
    }

    fn offer(&self, request: SelectionRequestEvent) {
        let property = if request.property == NONE {
            request.target
        } else {
            request.property
        };
        let cookie = if request.target == self.atoms.uri_list {
            self.conn.change_property8(
                PropMode::REPLACE,
                request.requestor,
                property,
                self.atoms.uri_list,
                &self.uris,
            )
        } else if request.target == self.atoms.TARGETS {
            self.conn.change_property32(
                PropMode::REPLACE,
                request.requestor,
                property,
                AtomEnum::ATOM,
                &[
                    self.atoms.TARGETS,
                    self.atoms.TIMESTAMP,
                    self.atoms.uri_list,
                ],
            )
        } else if request.target == self.atoms.TIMESTAMP {
            self.conn.change_property32(
                PropMode::REPLACE,
                request.requestor,
                property,
                AtomEnum::INTEGER,
                &[self.time],
            )
        } else {
            self.notify(request, NONE);
            return;
        };
        let property = if cookie.is_ok_and(|cookie| cookie.check().is_ok()) {
            property
        } else {
            NONE
        };
        self.notify(request, property);
    }

    fn notify(&self, request: SelectionRequestEvent, property: Atom) {
        let event = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor: request.requestor,
            selection: request.selection,
            target: request.target,
            property,
        };
        let _ = self
            .conn
            .send_event(false, request.requestor, EventMask::NO_EVENT, event);
        let _ = self.conn.flush();
    }

    fn escape_pressed(&self) -> Result<bool> {
        let Some(code) = self.escape else {
            return Ok(false);
        };
        let keys = self.conn.query_keymap()?.reply()?.keys;
        Ok(keys[usize::from(code / 8)] & (1 << (code % 8)) != 0)
    }
}

fn keycode(conn: &RustConnection, keysym: u32) -> Option<u8> {
    let setup = conn.setup();
    let first = setup.min_keycode;
    let count = setup.max_keycode.checked_sub(first)?.checked_add(1)?;
    let mapping = conn.get_keyboard_mapping(first, count).ok()?.reply().ok()?;
    let stride = usize::from(mapping.keysyms_per_keycode).max(1);
    let offset = mapping
        .keysyms
        .chunks(stride)
        .position(|keys| keys.contains(&keysym))?;
    first.checked_add(u8::try_from(offset).ok()?)
}

#[cfg(test)]
mod tests {
    use super::{PendingPositions, Target, VERSION, file_uris};
    use crate::ui::grid::drag_out::absolute_paths;

    #[test]
    fn formats_every_original_as_an_escaped_file_uri() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let files = ["/a/first file.png".into(), "/b/red#blue%.png".into()];
        assert_eq!(
            file_uris(&files).unwrap(),
            b"file:///a/first%20file.png\r\nfile:///b/red%23blue%25.png\r\n"
        );
        assert!(file_uris(&[]).is_none());
        assert!(file_uris(&["relative".into()]).is_none());
        let non_utf8 = OsString::from_vec(b"/a/\xff.png".to_vec());
        assert_eq!(
            file_uris(&[non_utf8.into()]).unwrap(),
            b"file:///a/%FF.png\r\n"
        );
    }

    #[test]
    fn exports_a_library_opened_by_a_relative_path() {
        let original = "Assets.library/images/item.info/sample image.png";
        let files = absolute_paths(vec![original.into()]).unwrap();
        assert!(files[0].is_absolute());
        assert!(
            file_uris(&files)
                .unwrap()
                .ends_with(b"/Assets.library/images/item.info/sample%20image.png\r\n")
        );
    }

    #[test]
    fn a_silent_target_blocks_only_its_window_and_proxy() {
        let target = |window, destination| Target {
            window,
            destination,
            version: VERSION,
        };
        let silent = target(1, 2);
        let same_proxy = target(3, 2);
        let other = target(4, 4);
        let mut pending = PendingPositions::default();

        assert!(pending.begin(silent));
        assert!(!pending.begin(silent));
        assert!(!pending.begin(same_proxy));
        assert!(pending.begin(other));
        assert_eq!(pending.finish(4), Some(other));
        assert!(!pending.awaits(other));
        assert!(pending.awaits(silent));

        assert_eq!(pending.finish(2), Some(silent));
        assert!(pending.begin(same_proxy));
    }
}
