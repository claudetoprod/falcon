use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::{Duration, Instant};

use eframe::egui;
use falcon_plugin_protocol::{HostMessage, MAX_HOST_MESSAGE, WindowMessage};

use crate::locale::tr;

const MAX_REQUEST_BYTES: u64 = 1024 * 1024;

pub(super) struct Session {
    child: Child,
    outgoing: SyncSender<HostMessage>,
    pub(super) incoming: Receiver<io::Result<WindowMessage>>,
    pub(super) name: String,
    pub(super) ready: bool,
    pub(super) reported_error: bool,
    pub(super) image_handoff: Option<super::handoff::Session>,
}

impl Session {
    pub(super) fn finish(sessions: impl IntoIterator<Item = Self>) {
        // The window allows one second for its exit handler. Share one
        // deadline across all windows, including time for IPC and cleanup.
        let deadline = Instant::now() + Duration::from_secs(2);
        let sessions: Vec<_> = sessions
            .into_iter()
            .filter(|s| s.send(HostMessage::Close))
            .collect();
        for mut session in sessions {
            while Instant::now() < deadline
                && session
                    .child
                    .try_wait()
                    .is_ok_and(|status| status.is_none())
            {
                for _ in session.incoming.try_iter().take(32) {}
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    pub(super) fn spawn(name: String, init: HostMessage, ctx: &egui::Context) -> io::Result<Self> {
        let ctx = ctx.clone();
        Self::spawn_with_command(name, init, window_command()?, move || ctx.request_repaint())
    }

    #[cfg(target_os = "linux")]
    pub(super) fn spawn_inline(
        init: HostMessage,
        xid: std::os::raw::c_ulong,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let mut command = window_command()?;
        command.args(["--inline-x11", &xid.to_string()]);
        command.env("GDK_BACKEND", "x11");
        Self::spawn_with_command(String::new(), init, command, wake)
    }

    fn spawn_with_command(
        name: String,
        init: HostMessage,
        mut command: Command,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let initial_frame = host_frame(&init)?;
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut stdin = BufWriter::new(child.stdin.take().expect("piped stdin"));
        let mut stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
        let (outgoing, to_child) = mpsc::sync_channel(8);
        let (from_child, incoming) = mpsc::sync_channel(32);
        let session = Self {
            child,
            outgoing,
            incoming,
            name,
            ready: false,
            reported_error: false,
            image_handoff: None,
        };
        std::thread::Builder::new()
            .name("falcon-plugin-output".into())
            .spawn(move || {
                if send_frame(&mut stdin, &initial_frame).is_err() {
                    return;
                }
                for message in to_child {
                    let frame = match host_frame(&message) {
                        Ok(frame) => frame,
                        Err(_) if let HostMessage::Result { id, .. } = message => {
                            let Ok(frame) = host_frame(&HostMessage::Error {
                                id,
                                message: "Plugin API response is too large. Request fewer items at a time.".into(),
                            }) else {
                                break;
                            };
                            frame
                        }
                        Err(_) => break,
                    };
                    if send_frame(&mut stdin, &frame).is_err() {
                        break;
                    }
                }
            })?;
        std::thread::Builder::new()
            .name("falcon-plugin-input".into())
            .spawn(move || {
                let mut line = Vec::new();
                loop {
                    line.clear();
                    let result = stdout
                        .by_ref()
                        .take(MAX_REQUEST_BYTES)
                        .read_until(b'\n', &mut line);
                    let message = match result {
                        Ok(0) => break,
                        Ok(_) if line.last() == Some(&b'\n') => {
                            serde_json::from_slice(&line).map_err(io::Error::from)
                        }
                        Ok(_) => Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "Incomplete plugin message",
                        )),
                        Err(error) => Err(error),
                    };
                    let failed = message.is_err();
                    if from_child.send(message).is_err() {
                        return;
                    }
                    wake();
                    if failed {
                        break;
                    }
                }
                drop(from_child);
                wake();
            })?;
        Ok(session)
    }

    pub(super) fn send(&self, message: HostMessage) -> bool {
        self.outgoing.try_send(message).is_ok()
    }

    pub(super) fn startup_error(&mut self) -> Option<&'static str> {
        match self.child.try_wait() {
            Ok(None) => None,
            #[cfg(target_os = "linux")]
            // The dynamic loader exits before the helper can send a message.
            Ok(Some(status)) if status.code() == Some(127) => Some(tr(
                "Plugin windows require WebKitGTK 4.1. Install the WebKitGTK runtime for your Linux distribution.",
            )),
            Ok(Some(_)) | Err(_) => Some(tr("The plugin window could not start")),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn send_frame(stream: &mut impl Write, frame: &[u8]) -> io::Result<()> {
    stream.write_all(frame)?;
    stream.flush()
}

// Stop encoding when the child would reject the frame. Write nothing to the
// pipe until the entire record fits.
fn host_frame(message: &HostMessage) -> io::Result<Vec<u8>> {
    #[derive(Default)]
    struct Frame(Vec<u8>);

    impl Write for Frame {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if bytes.len() >= MAX_HOST_MESSAGE - self.0.len() {
                return Err(io::Error::other("Plugin message is too large"));
            }
            self.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let mut frame = Frame::default();
    serde_json::to_writer(&mut frame, message)?;
    frame.0.push(b'\n');
    Ok(frame.0)
}

#[cfg(target_os = "linux")]
fn window_command() -> io::Result<Command> {
    let executable = std::env::current_exe()?;
    let packaged = executable.with_file_name("../lib/falcon/falcon-plugin-window");
    let sibling = executable.with_file_name("falcon-plugin-window");
    let helper = [packaged, sibling]
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| io::Error::new(
            io::ErrorKind::NotFound,
            tr("Falcon could not find its plugin window helper. Reinstall Falcon or build falcon-plugin-window."),
        ))?;
    Ok(Command::new(helper))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn window_command() -> io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("--plugin-window");
    Ok(command)
}
