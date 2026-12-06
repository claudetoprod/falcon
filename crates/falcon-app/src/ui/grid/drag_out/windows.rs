//! Explorer-compatible file drags on the window's OLE thread.

use std::mem::{ManuallyDrop, size_of};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::{copy_nonoverlapping, null_mut};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{COLORREF, GlobalFree, HGLOBAL, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, DVASPECT_CONTENT, FORMATETC,
    IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{CF_HDROP, DROPEFFECT_COPY, OleInitialize, OleUninitialize};
use windows::Win32::UI::Shell::{
    BHID_DataObject, CLSID_DragDropHelper, Common::ITEMIDLIST, DROPFILES, IDragSourceHelper,
    IShellItemArray, SHCreateDataObject, SHCreateShellItemArrayFromIDLists, SHDRAGIMAGE,
    SHDoDragDrop, SHParseDisplayName,
};
use windows::core::{BOOL, Error, PCWSTR};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetCursorPos, WindowFromPoint,
};

pub(super) fn supported(frame: &eframe::Frame) -> bool {
    window(frame).is_some()
}

fn window(frame: &eframe::Frame) -> Option<HWND> {
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

pub(super) fn start(
    frame: &eframe::Frame,
    files: Vec<PathBuf>,
    image: Vec<u8>,
    completed: impl Fn(bool) + Send + 'static,
) -> Result<(), String> {
    let window = window(frame).ok_or("the Windows window handle is unavailable")?;
    let paths = paths(files)?;
    let dropped_on_source = {
        let _ole = Ole::initialize().map_err(|error| error.to_string())?;
        let data = shell_files(&paths)
            .map_or_else(|| drop_files(&paths), Ok)
            .map_err(|error| error.to_string())?;
        set_preview(&data, &image);
        // SAFETY: the window belongs to this thread and the data object lives through the drag.
        // The Shell supplies the drop source and ends the drag on Escape or mouse release.
        let effect = unsafe { SHDoDragDrop(Some(window), &data, None, DROPEFFECT_COPY) }
            .map_err(|error| error.to_string())?;
        effect.0 & DROPEFFECT_COPY.0 != 0 && source_under_pointer(window)
    };
    completed(dropped_on_source);
    Ok(())
}

fn source_under_pointer(source: HWND) -> bool {
    let mut point = Default::default();
    // SAFETY: GetCursorPos writes to a live point. The remaining calls only query window handles.
    unsafe {
        GetCursorPos(&mut point) != 0 && GetAncestor(WindowFromPoint(point), GA_ROOT) == source.0
    }
}

pub(super) fn absolute_paths(files: Vec<PathBuf>) -> std::io::Result<Vec<PathBuf>> {
    // Use the same paths for OLE and the returned-file filter. Resolving a
    // relative path does not open the file or change its drive letter.
    files.into_iter().map(std::path::absolute).collect()
}

fn paths(files: Vec<PathBuf>) -> Result<Vec<Vec<u16>>, String> {
    if files.is_empty() {
        return Err("there are no files to drag".into());
    }
    files
        .into_iter()
        .map(|path| {
            let mut wide: Vec<_> = path.as_os_str().encode_wide().collect();
            if wide.contains(&0) {
                return Err("a file path contains a null character".into());
            }
            wide.push(0);
            Ok(wide)
        })
        .collect()
}

struct Ole;

impl Ole {
    fn initialize() -> windows::core::Result<Self> {
        // SAFETY: called on the UI thread. Even when winit has initialized OLE already, the
        // successful call needs its own matching OleUninitialize.
        unsafe { OleInitialize(None)? };
        Ok(Self)
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: balances this guard's initialization on the same thread.
        unsafe { OleUninitialize() };
    }
}

struct ShellItemId(*mut ITEMIDLIST);

impl Drop for ShellItemId {
    fn drop(&mut self) {
        // SAFETY: SHParseDisplayName allocated this item ID with the COM allocator.
        unsafe { CoTaskMemFree(Some(self.0.cast())) };
    }
}

fn shell_files(paths: &[Vec<u16>]) -> Option<IDataObject> {
    // Hand shares and verbatim paths directly to the drop target. Resolving them here can
    // access a network share or reject the extended path before the drag starts.
    if paths
        .iter()
        .any(|path| path.starts_with(&[u16::from(b'\\'); 2]))
    {
        return None;
    }
    let ids = paths
        .iter()
        .map(|path| {
            let mut item = ShellItemId(null_mut());
            // SAFETY: path is NUL-terminated and item is writable. The guard frees the output.
            unsafe { SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut item.0, 0, None) }
                .ok()?;
            (!item.0.is_null()).then_some(item)
        })
        .collect::<Option<Vec<_>>>()?;
    let pointers: Vec<_> = ids.iter().map(|item| item.0.cast_const()).collect();
    // SAFETY: all item IDs are valid and remain allocated until the Shell copies them.
    let array: IShellItemArray = unsafe { SHCreateShellItemArrayFromIDLists(&pointers) }.ok()?;
    // SAFETY: the array is live and BHID_DataObject binds it as an IDataObject.
    unsafe { array.BindToHandler(None, &BHID_DataObject) }.ok()
}

const FILE_DROP_FORMAT: FORMATETC = FORMATETC {
    cfFormat: CF_HDROP.0,
    ptd: null_mut(),
    dwAspect: DVASPECT_CONTENT.0,
    lindex: -1,
    tymed: TYMED_HGLOBAL.0 as u32,
};

struct GlobalStorage(HGLOBAL);

impl Drop for GlobalStorage {
    fn drop(&mut self) {
        // SAFETY: this handle remains ours unless SetData has accepted it.
        let _ = unsafe { GlobalFree(Some(self.0)) };
    }
}

/// Give file drop targets the exact paths when the Shell cannot resolve an item ID.
fn drop_files(paths: &[Vec<u16>]) -> windows::core::Result<IDataObject> {
    let names: Vec<_> = paths.iter().flatten().copied().chain([0]).collect();
    // SAFETY: OLE is initialized on this thread. The object accepts formats through SetData.
    let data: IDataObject = unsafe { SHCreateDataObject(None, None, None) }?;
    let header = DROPFILES {
        pFiles: size_of::<DROPFILES>() as u32,
        fWide: BOOL(1),
        ..Default::default()
    };
    let size = size_of::<DROPFILES>() + size_of::<u16>() * names.len();
    // SAFETY: allocate a movable block for a DROPFILES header and the UTF-16 names.
    let storage = GlobalStorage(unsafe { GlobalAlloc(GMEM_MOVEABLE, size) }?);
    // SAFETY: the handle owns the allocation just made.
    let bytes = unsafe { GlobalLock(storage.0) }.cast::<u8>();
    if bytes.is_null() {
        return Err(Error::from_thread());
    }
    // SAFETY: the locked block is large enough for the header and names, with no overlap.
    unsafe {
        bytes.cast::<DROPFILES>().write(header);
        copy_nonoverlapping(
            names.as_ptr(),
            bytes.add(size_of::<DROPFILES>()).cast(),
            names.len(),
        );
        let _ = GlobalUnlock(storage.0);
    }
    let medium = STGMEDIUM {
        tymed: TYMED_HGLOBAL.0 as u32,
        u: STGMEDIUM_0 { hGlobal: storage.0 },
        pUnkForRelease: ManuallyDrop::new(None),
    };
    // SAFETY: medium and format agree. On success SetData owns the allocation.
    unsafe { data.SetData(&FILE_DROP_FORMAT, &medium, true) }?;
    std::mem::forget(storage);
    Ok(data)
}

fn set_preview(data: &IDataObject, png: &[u8]) {
    let Ok(image) = image::load_from_memory_with_format(png, image::ImageFormat::Png) else {
        return;
    };
    let mut image = image.into_rgba8();
    let (Ok(width), Ok(height)) = (i32::try_from(image.width()), i32::try_from(image.height()))
    else {
        return;
    };
    // SAFETY: OLE is initialized and the class ID selects the system drag-image helper.
    let helper: windows::core::Result<IDragSourceHelper> =
        unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) };
    let Ok(helper) = helper else { return };
    // The Shell premultiplies alpha. Only swap the red and blue channels for the DIB.
    for pixel in image.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    // SAFETY: info describes a top-down 32-bit DIB and bits is a valid out pointer.
    let Ok(bitmap) = (unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) })
    else {
        return;
    };
    if bits.is_null() {
        // SAFETY: the bitmap is ours until we pass it to the drag-image helper.
        let _ = unsafe { DeleteObject(bitmap.into()) };
        return;
    }
    let image = image.as_raw();
    // SAFETY: the DIB has four bytes per pixel and the decoded buffer has the same dimensions.
    unsafe { copy_nonoverlapping(image.as_ptr(), bits.cast(), image.len()) };
    let preview = SHDRAGIMAGE {
        sizeDragImage: SIZE {
            cx: width,
            cy: height,
        },
        ptOffset: POINT {
            x: width / 2,
            y: height / 2,
        },
        hbmpDragImage: bitmap,
        crColorKey: COLORREF(u32::MAX),
    };
    // SAFETY: the live bitmap and data object remain valid through the call.
    if unsafe { helper.InitializeFromBitmap(&preview, data) }.is_err() {
        // SAFETY: a failed initialization did not install the preview. Delete the bitmap if
        // the helper left it allocated. DeleteObject also accepts an invalid handle and fails.
        let _ = unsafe { DeleteObject(bitmap.into()) };
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    use windows::Win32::System::Ole::ReleaseStgMedium;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    use super::*;

    fn read_drop_files(data: &IDataObject) -> Vec<PathBuf> {
        // SAFETY: request a movable file-drop block and release it when all names are read.
        unsafe {
            let mut medium = data.GetData(&FILE_DROP_FORMAT).unwrap();
            let drop = HDROP(medium.u.hGlobal.0);
            let count = DragQueryFileW(drop, u32::MAX, None);
            let paths = (0..count)
                .map(|index| {
                    let length = DragQueryFileW(drop, index, None) as usize;
                    let mut name = vec![0; length + 1];
                    DragQueryFileW(drop, index, Some(&mut name));
                    PathBuf::from(OsString::from_wide(&name[..length]))
                })
                .collect();
            ReleaseStgMedium(&mut medium);
            paths
        }
    }

    #[test]
    fn shell_data_preserves_multiple_unicode_files() {
        let _ole = Ole::initialize().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("Folder");
        std::fs::create_dir(&other).unwrap();
        let files = vec![
            dir.path().join("設計 🦅.pdf"),
            other.join("échantillon.txt"),
        ];
        for file in &files {
            std::fs::write(file, b"sample").unwrap();
        }

        let data = shell_files(&paths(files.clone()).unwrap()).unwrap();
        let read = read_drop_files(&data);
        assert_eq!(read.len(), files.len());
        for (actual, expected) in read.iter().zip(&files) {
            assert_eq!(
                std::fs::canonicalize(actual).unwrap(),
                std::fs::canonicalize(expected).unwrap()
            );
        }
    }

    #[test]
    fn a_relative_library_uses_the_same_paths_for_export_and_return() {
        let _ole = Ole::initialize().unwrap();
        let relative = PathBuf::from(r"Assets.library\images\item.info\sample.png");
        let files = absolute_paths(vec![relative.clone()]).unwrap();
        assert!(files[0].is_absolute());
        assert!(files[0].ends_with(&relative));
        let data = drop_files(&paths(files.clone()).unwrap()).unwrap();
        assert_eq!(read_drop_files(&data), files);
    }

    #[test]
    fn unresolved_shell_items_keep_their_unicode_paths() {
        let _ole = Ole::initialize().unwrap();
        let files = vec![
            PathBuf::from(r"\\server\share\設計 🦅.pdf"),
            PathBuf::from(format!(r"\\?\C:\{}\長い名前.txt", "x".repeat(249))),
        ];
        let paths = paths(files.clone()).unwrap();
        assert!(shell_files(&paths).is_none());
        let data = drop_files(&paths).unwrap();
        assert_eq!(read_drop_files(&data), files);
    }
}
