# Retired Desktop Tests

Falcon used two temporary branches to test file transfers and window controls on a desktop. Each branch ran its own GitHub Actions workflow against a specific build. Neither workflow runs in the [main CI pipeline](../.github/workflows/ci.yml). The results apply to the builds under test.

## Windows File Transfer and Zoom

The `qa/pointer-platform-checks` branch tested whether Windows could copy original files from Falcon into File Explorer. It also checked that a drag on a zoom slider changed the image size without moving the window.

The test opened a disposable library with a relative path and again with an absolute path. It used mouse input to select one image and then two images. A Windows drop target checked the paths and confirmed that Falcon offered a copy operation. The test also compared the SHA-256 hashes of the Explorer copies with the original files. Escape canceled a drag, and the next drag had to work. Both originals had to remain in the library without changes.

The zoom test measured the grid cards, the image in the viewer, and the window bounds before and after each drag. A separate drag on the empty toolbar had to move the window. The branch also stored screenshots of Mac drag previews for visual comparison.

The Windows tests depended on an interactive desktop, display scale, and toolbar positions. The [hosted Windows test record](../ROADMAP.md#hosted-windows-drag-test-2026-12-06) describes the file transfer results.

## Linux Wayland File Drop

The `qa/wayland-delayed-drop` branch tested a delay between the release of the mouse button and the arrival of a file address. A GTK application waited 2.3 seconds before it sent the address of a PNG file. The test used an isolated Weston session and disposable libraries.

| Action During the Delay | Expected Result |
| --- | --- |
| Stay in the same view | Falcon imports one file with the same SHA-256 hash as the source. |
| Open another folder | Falcon discards the late drop. Neither folder receives the file. |
| Switch to another library | Falcon discards the late drop. Neither library receives the file. |

The first case confirms that file transfer works. The other two cases detect an import into a destination that the user did not select for the drop.

## Branch Cleanup

The two QA branches contained test tools and evidence. Their removal left the application and the tests on `main` unchanged. The other eight branches had no unique patches.

| Branch | Work Already Included in Main |
| --- | --- |
| `dialog-owner` | Window ownership and installation updates |
| `windows-portable` | Portable Windows package |
| `fix/grid-drag-preview` | Grid drag previews |
| `fix/folder-counts-portrait-thumbnails` | Folder counts, portrait thumbnails, and RAW dimensions |
| `fix/linux-grid-file-drag` | Linux file transfer from the grid |
| `fix/portable-pdf-drag-preview` | PDF previews during a drag |
| `fix/windows-grid-file-drag` | Windows file transfer from the grid |
| `fix/zoom-slider-window-drag` | Zoom slider and window drag behavior |
