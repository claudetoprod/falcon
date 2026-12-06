//! Recover the primary release position without changing winit's pointer grab.

use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};

use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::record::{self, ConnectionExt as _, ElementHeader, Range, Range8};
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    BUTTON_RELEASE_EVENT, ButtonReleaseEvent, ConnectionExt as _, KeyButMask, MOTION_NOTIFY_EVENT,
    MotionNotifyEvent, QUERY_POINTER_REQUEST, QueryPointerReply, Window,
};
use x11rb::rust_connection::RustConnection;
use x11rb::x11_utils::TryParse;

use super::{Position, Result, STATUS_TIMEOUT};

const FROM_SERVER: u8 = 0;
const START_OF_DATA: u8 = 4;
const PACKET_SIZE: usize = 32;

pub(super) fn supported() -> bool {
    x11rb::connect(None).is_ok_and(|(conn, _)| {
        conn.extension_information(record::X11_EXTENSION_NAME)
            .is_ok_and(|info| info.is_some())
    })
}

pub(super) struct Monitor {
    context: record::Context,
    ready: Receiver<()>,
    release: Receiver<Option<Position>>,
    worker: JoinHandle<()>,
}

pub(super) enum Outcome {
    Waiting,
    Released(Position),
    Canceled,
}

impl Monitor {
    pub(super) fn start(control: &RustConnection, root: Window) -> Result<Self> {
        // Core RECORD packets have no device ID. Abort if the set of
        // pointers changes while this gesture is active.
        control.xinput_xi_query_version(2, 0)?.reply()?;
        control
            .xinput_xi_select_events(
                root,
                &[xinput::EventMask {
                    deviceid: xinput::Device::ALL.into(),
                    mask: vec![xinput::XIEventMask::HIERARCHY],
                }],
            )?
            .check()?;
        let devices = control
            .xinput_xi_query_device(xinput::Device::ALL_MASTER)?
            .reply()?;
        if devices
            .infos
            .iter()
            .filter(|device| device.enabled && device.type_ == xinput::DeviceType::MASTER_POINTER)
            .count()
            != 1
        {
            return Err("Native X11 file drags require one active pointer".into());
        }

        let mapping = control.get_pointer_mapping()?.reply()?.map;
        let primary = primary_button(&mapping).ok_or("The X11 primary button is disabled")?;
        let (data, _) = x11rb::connect(None)?;
        let client = control.setup().resource_id_base;
        let context = control.generate_id()?;
        control
            .record_create_context(
                context,
                ElementHeader::default(),
                &[client],
                &[Range {
                    core_replies: Range8 {
                        first: QUERY_POINTER_REQUEST,
                        last: QUERY_POINTER_REQUEST,
                    },
                    device_events: Range8 {
                        first: BUTTON_RELEASE_EVENT,
                        last: MOTION_NOTIFY_EVENT,
                    },
                    ..Default::default()
                }],
            )?
            .check()?;
        let (ready_tx, ready) = mpsc::channel();
        let (release_tx, release) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("falcon-x11-release".into())
            .spawn(move || {
                let point = capture(&data, context, client, root, primary, ready_tx)
                    .ok()
                    .flatten();
                let _ = release_tx.send(point);
            });
        match worker {
            Ok(worker) => Ok(Self {
                context,
                ready,
                release,
                worker,
            }),
            Err(error) => {
                let _ = control.record_free_context(context);
                Err(error.into())
            }
        }
    }

    pub(super) fn wait_ready(&self) -> Result<()> {
        self.ready.recv_timeout(STATUS_TIMEOUT)?;
        Ok(())
    }

    pub(super) fn poll(&self) -> Outcome {
        match self.release.try_recv() {
            Ok(Some(point)) => Outcome::Released(point),
            Err(mpsc::TryRecvError::Empty) => Outcome::Waiting,
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => Outcome::Canceled,
        }
    }

    pub(super) fn stop(self, control: &RustConnection) {
        if control
            .record_free_context(self.context)
            .is_ok_and(|cookie| cookie.check().is_ok())
        {
            let _ = self.worker.join();
        }
    }
}

fn capture(
    data: &RustConnection,
    context: record::Context,
    client: u32,
    root: Window,
    primary: u8,
    ready: mpsc::Sender<()>,
) -> Result<Option<Position>> {
    let mut point = None;
    for reply in data.record_enable_context(context)? {
        let reply = reply?;
        if reply.category == START_OF_DATA {
            ready.send(())?;
        }
        if reply.category != FROM_SERVER {
            continue;
        }
        if reply.client_swapped || !reply.data.len().is_multiple_of(PACKET_SIZE) {
            return Ok(None);
        }
        // The first pointer reply is ordered with device input. Later polls
        // serve only the preview and never replace this seed.
        if reply.xid_base == client && point.is_none() {
            let (seed, _) = QueryPointerReply::try_parse(&reply.data)?;
            if !seed.same_screen || seed.root != root || !seed.mask.contains(KeyButMask::BUTTON1) {
                return Ok(None);
            }
            point = Some((seed.root_x, seed.root_y));
        } else if reply.xid_base == 0 {
            match follow_pointer(root, point, primary, &reply.data)? {
                DeviceInput::Held(updated) => point = updated,
                DeviceInput::Released(point) => return Ok(point),
            }
        }
    }
    Ok(None)
}

#[derive(Debug, PartialEq)]
enum DeviceInput {
    Held(Option<Position>),
    Released(Option<Position>),
}

fn primary_button(mapping: &[u8]) -> Option<u8> {
    let index = mapping.iter().position(|button| *button == 1)?;
    u8::try_from(index + 1).ok()
}

fn follow_pointer(
    root: Window,
    mut point: Option<Position>,
    primary: u8,
    data: &[u8],
) -> Result<DeviceInput> {
    let (packets, _) = data.as_chunks::<PACKET_SIZE>();
    for packet in packets {
        match packet[0] {
            MOTION_NOTIFY_EVENT if point.is_some() => {
                let (motion, _) = MotionNotifyEvent::try_parse(packet)?;
                if motion.root != root {
                    return Ok(DeviceInput::Released(None));
                }
                point = Some((motion.root_x, motion.root_y));
            }
            BUTTON_RELEASE_EVENT if ButtonReleaseEvent::try_parse(packet)?.0.detail == primary => {
                return Ok(DeviceInput::Released(point));
            }
            _ => {}
        }
    }
    Ok(DeviceInput::Held(point))
}

#[cfg(test)]
mod tests {
    use super::*;
    use x11rb::x11_utils::Serialize;

    #[test]
    fn motion_after_the_primary_release_does_not_change_the_drop_point() {
        let motion = |x| {
            MotionNotifyEvent {
                response_type: MOTION_NOTIFY_EVENT,
                root: 1,
                root_x: x,
                root_y: 50,
                time: 42,
                ..Default::default()
            }
            .serialize()
        };
        let release = |detail| {
            ButtonReleaseEvent {
                response_type: BUTTON_RELEASE_EVENT,
                detail,
                time: 42,
                ..Default::default()
            }
            .serialize()
        };
        let data = [motion(25), release(2), motion(100), release(1), motion(25)].concat();
        assert_eq!(
            follow_pointer(1, Some((25, 50)), 1, &data).unwrap(),
            DeviceInput::Released(Some((100, 50)))
        );
        assert_eq!(
            follow_pointer(1, None, 1, &data).unwrap(),
            DeviceInput::Released(None)
        );
    }
    #[test]
    fn a_swapped_button_map_uses_the_mapped_primary_release() {
        let primary = primary_button(&[3, 2, 1]).unwrap();
        let released = |detail| {
            ButtonReleaseEvent {
                response_type: BUTTON_RELEASE_EVENT,
                detail,
                ..Default::default()
            }
            .serialize()
        };
        let point = Some((25, 50));
        assert_eq!(
            follow_pointer(1, point, primary, &released(1)).unwrap(),
            DeviceInput::Held(point)
        );
        assert_eq!(
            follow_pointer(1, point, primary, &released(3)).unwrap(),
            DeviceInput::Released(point)
        );
        assert_eq!(primary_button(&[1, 2, 3]), Some(1));
        assert_eq!(primary_button(&[0, 2, 3]), None);
    }
}
