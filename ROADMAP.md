# Roadmap

The public release is early alpha. The source on `main` includes the candidate that passed the [three-platform internal alpha](#release-status). Three documents track Falcon's features, file formats, and plugins.

- [PARITY.md](PARITY.md): every Eagle 4.0.0 feature, with falcon's status checked against its code.
- [FORMATS.md](FORMATS.md): every file format falcon handles, compared with Eagle's set.
- [PLUGINS.md](PLUGINS.md): the local plugin interface and the parts of Eagle's platform that Falcon supports.

## Three-Platform Beta

Falcon reaches its first beta when one version passes the same daily library workflow on Apple Silicon macOS, Windows 11 x86-64, and Ubuntu 24.04 x86-64. A person can use Falcon alone. Eagle is needed only for the compatibility check on macOS and Windows.

| Acceptance check | Required result on each system |
| --- | --- |
| Installation | Install a package built from the candidate commit on a clean test account. Launch it without developer tools, create a library, and reopen an existing library. |
| Library work | Import files and a folder. Create and rename folders, move items, edit tags and ratings, search, filter, use Trash, and restore an item. Quit and reopen. Check that edits persist. |
| Preview and export | View and zoom a common image, read and search a multi-page PDF, and play a bundled-codec media sample. Export the original through Falcon. Copy a multiple selection to the system file manager. Compare the exported bytes with the source files. |
| Library safety | Interrupt a write and retry. Open a damaged or unsupported sample. Falcon must keep the library usable, report failures, and preserve original files. Check for lost edits, extra records, or damaged metadata. |
| Portability | Transfer a disposable library between all three systems. Check the files, tags, ratings, and folder assignments after each transfer. Open the edited copy in Eagle on macOS and Windows. |

The release record identifies the common commit, package hashes, systems tested, and results. Ubuntu needs one tested installation path for the beta. Test the file manager on X11 and Wayland if the release claims both. Record the macOS version and the signature status of each package. The public Mac handoff also requires Developer ID signing and notarization.

Stop feature development when all three packages pass these checks with no known crash, hang, data loss, or defect that blocks a required step. Tag that commit for the beta and hand off the packages, results, and known limitations. Until then, prioritize fixes that unblock a check. The full Eagle feature map, additional formats, and a larger plugin system remain later work. Dashboard and Search by Image stay optional.

### Beta Verification (2026-12-05)

The installed beta package came from commit `ffc889510512581833342c69bc525fd1325b85dc`. On macOS 27.0, the app created a library, imported seven synthetic originals, organized an item with a folder, tag, and rating, searched and filtered, restored an item from Trash, then reopened the library with its edits intact. PDF search, bundled VP9 playback, IFC geometry, byte-identical export, and Finder multi-item export also passed. A separate CLI test interrupted a real folder write with `SIGXFSZ`; all 24 baseline file hashes stayed intact, the library reopened with seven items and two folders, and a retry succeeded. A fast image-slider drag moved the window 21 points as zoom changed from 100% to 125%. This repeated twice. A slower hover kept the frame fixed.

On Ubuntu 24.04.4, the same commit's `.deb` ran from an alternate dpkg root. The installed app opened the shared library, imported and assigned test assets, searched a PDF, and played bundled media. A folder retry contained the input typo `AAftefterr`, so that retry does not verify the intended name. The Mac and Ubuntu apps transferred the same library in both directions. After the Mac → Ubuntu → Mac round trip, all seven original files, item and folder IDs, tags, rating, and live or Trash state matched the baseline. The Mac Eagle check stopped at Eagle 4.0.0's first-run **No Network** dialog. No Windows installer was available for this candidate. These checks do not complete the three-platform beta or provide a three-platform signoff. The Mac package was ad hoc signed; Developer ID signing, notarization, and a macOS 12 test remain open.

### Mac Beta Retest (2026-12-06)

Falcon 0.1.4 from commit `56ae2b02ab4b2cad77038a3754ae75330520e6a6` passed checksum and deep signature checks in the arm64 macOS 27.0 guest. The DMG SHA-256 was `b44094d110e94fe6165a435e0f09f620faf48a10b6056d3ca6ad33cb0b769e16`. The copied executable SHA-256 was `850fbdaf49c9fcd91a9ca7289a933f4e3a4ede9e506caf62484464ddca94cb00`. The installed app created, renamed, and nested folders, assigned an asset, and saved a note. After quit and reopen, the folders and item record remained intact. All seven source hashes, item IDs, and modification index entries matched. PDF search, bundled VP8 playback, ordinary image zoom, and a clear damaged-PDF error also passed. A separate same-commit CLI test interrupted a folder write with `SIGXFSZ`; all 29 baseline files retained their bytes, and a retry created one folder while preserving the originals, item records, and index.

The slider A/B used one signed diagnostic copy (SHA-256 `50dee942168449252fe7aedb47cb133ecc581b12d637753a40abcce962733e85`) built from scratch patch `b1e14a145f7fdcbd519571de10742343990ac95de785fe867a62084b76800a41` on `56ae2b02`. Both arms used the same library and frame. Only the app's explicit egui `StartDrag` request changed. A cold slider drag moved the window 21 points and changed zoom from 100% to 125% in both arms. A hover-first drag kept the frame fixed. Suppressing `StartDrag` stopped the blank-toolbar drag at one tested position, but it did not stop the cold slider movement. This result points to native window movement rather than an app `StartDrag` request. At that stage, the cold movement remained open, and the A/B did not validate a complete workaround.

Fable's diagnostic and geometry advice informed an opaque-view prototype, which did not fix the cold movement. Opus authored a safe-layout candidate. The Falcon team aligned the controls and tested the native app. On the native-tested `5e82ad14` build, viewer and grid zoom worked without moving the window. Blank-toolbar dragging, Window > Zoom, and fullscreen restore also passed. After fullscreen, a cold viewer drag changed zoom from 100% to 406% with the frame unchanged. The private integration commit `1626c4184defac0363f8a245a21c493def8428f4` has identical product files to `5e82ad14`; only its Linux packaging script differs. Its canonical DMG SHA-256 is `b5851faa5945f354a82ec81bb5a1ac8d91272302ccb365e4c1da0035946be925`. The read-only mount passed strict ad hoc signature checks, and headless FFmpeg, IFC, and plugin checks passed.

The installed `1626c418` DMG also passed native smoke in the same private arm64 macOS 27 guest. The copied executable SHA-256 was `edac9a7cf3f619be54c9138dcaf1c9b1b8cd075ab6f73aed2d814485eb21460b`. A cold drag on the painted viewer thumb changed zoom from 100% to 406% with frame `(0,30,1024,681)` unchanged. After native Window Zoom and fullscreen, Control-Command-F restored the exact normal frame `(50,80,920,590)`. A separate real toolbar drag set frame `(95,105,920,590)`, and fullscreen returned to that exact frame. Both test apps closed normally in the private guest; the physical host was not involved. A separate Accessibility frame-setting check returned `(0,30,1024,682)` after fullscreen on both `56ae2b02` and `1626c418`. The same discrepancy on the baseline makes it distinct from the successful native Zoom and real-drag paths.

The macOS 27.0 guest installed the arm64 package from `c838aa6b`. Its DMG SHA-256 was `ceaea8ab603d159a785ff385114ef91ccf9fa00006317fa4bec559efa919f475`. The checksum and strict ad hoc signature checks passed. Home, the grid, the PDF reader, and the image viewer used the same lower toolbar row. The sidebar and inspector controls aligned with that row. A fast image slider drag changed zoom from 100% to 800%. The window stayed at `(0,30,1024,681)` throughout the drag. The physical Windows package check remains open.

### Ubuntu Print Retest (2026-12-06)

The packaged `.deb` from commit `f120accb81c5d19a2f632be6335ed14736c9db22` passed PDF print-to-file in private Xvfb. Page two in landscape produced one 792 × 612 point page with the expected text. The output SHA-256 was `2c75b38b35b1c5e601c053737f3110cb78ca47cc49ea79fec89730cff362d1ed`. The tested `.deb` SHA-256 was `8d97dcc2e1d91b4c901ad578e9606b17df7912ecf5f0d4b07e65137bf6982a66`. The package ran from an alternate dpkg root. This check does not verify a clean-system install or AppImage FUSE.

### Ubuntu Native Drag Retest (2026-12-06)

The installed `f120acc` Ubuntu app also passed outbound file copy on X11 and Wayland. The two selected originals reached the file manager with matching hashes, and the library files stayed unchanged. On Wayland, a desktop drop canceled and a retry succeeded. Delayed incoming drops canceled after a folder or library switch. With the destination unchanged, Falcon imported the file with the original hash. Wayland used private Weston on Ubuntu 24.04.4. These tests do not establish clean-system installation or AppImage FUSE.

### Ubuntu 1626 Package Smoke (2026-12-06)

The `.deb` from `1626c418` had SHA-256 `55c68228b3fb8a9d1270c4dae0bd28a1f69b65944b98d816da680173b85c61fa`. In a private Xvfb/Openbox session, the installed app opened the existing two-item library and folder. A grid-slider drag enlarged the blue card from about 195 to 419 pixels while the client position stayed at `(2,40)` in a 1280 × 800 display. The package used an alternate dpkg root. Clean-system installation and AppImage FUSE remain untested. The companion AppImage artifact SHA-256 is `dc104e04b1ff1d830fb931e247bd2667cf27333f3bfae3fb50ef0eebc4405334`.

### Ubuntu Shared Toolbar Check (2026-12-06)

On Ubuntu 24.04.4, the `.deb` from `c838aa6b` installed in an alternate dpkg root. The package SHA-256 was `3076b994e391c03de40f42185453a6662132e88dac7d9eac537688a8aa1c5cc2`. Home used the local Dashboard plugin in a private Xvfb and Openbox session. Home, the grid, the image viewer, and the PDF reader placed their controls on the same row. A paced image slider drag changed zoom from 100% to 645%. The 1280 × 800 window stayed at `(2,40)`. A zero-delay synthetic drag left zoom unchanged. The test did not establish that separate frames received those events. A second drag used eight pointer moves at 50 ms intervals. Zoom reached 645% and the window kept the same position and size. A clean-system install remains open.

### Hosted Windows Drag Test (2026-12-06)

The [desktop test record](docs/retired-qa.md) describes the Windows pointer checks and the delayed file drop test on Linux Wayland.

Hosted Windows tests on `c611b837f397002838925c3b3b49dbecc34945f8` opened `.\QA.library` by relative path and passed single-file and multi-file OLE transfer, expected original paths and hashes, Escape cancellation, retry, and Explorer copies. Absolute-path checks also passed. [Hosted run](https://github.com/claudetoprod/falcon/actions/runs/47646516341). This tested public source on a hosted runner. It does not test the private installer or a physical Windows desktop.

### Physical Windows Library Transfer (2026-12-06)

The Windows 11 Pro test machine received the same `c838aa6b` source tree as macOS and Ubuntu. Cargo read all 12 workspace members on Windows. The machine also received the disposable library that Ubuntu returned to the Mac. Its archive SHA-256 was `90f282ee2b6cd475662b1049e81f769ae3e87c6d8f671b9f716ec5e6621d92da`.

After extraction on Windows, all seven original files matched the Mac baseline by SHA-256. The two folder IDs and names matched. Item IDs, tags, ratings, Trash state, and folder assignments also matched. This check used PowerShell to read the files. The Windows installer, the Falcon workflow, and the Eagle reopen remain open.

### Physical Windows Package Check (2026-12-06)

Windows 11 Pro built the x64 installer and portable ZIP from `c838aa6b`. The installer SHA-256 was `d84b393162dc95b4ad8e98c5f3a2620ece1040dffbbbfe793d0ffb5b6cb54839`. The ZIP SHA-256 was `e186f48cd2ff39e02d7116ce345ace4e16d720e9863aa15653ac302b075a22d7`. Both checksum checks passed. The staged and extracted program files matched. The packaged IFC worker started.

The native PDF suite exercised 48 checks with `HOME` set and again with `HOME` unset. The optional large PDF fixture was absent. FFmpeg passed 40 checks against the staged installer files and again against the extracted portable files. The suite skipped its optional external media sample. The installer run on a clean account, installed app workflow, and Eagle reopen remain open.

### Physical Windows Library Workflow (2026-12-06)

The native Windows CLI and local API passed 13 checks on `c838aa6b` with a new disposable library. The checks covered folder creation and rename, file import, item edits, search, and Trash. The folder tree and original file bytes matched after an Eagle pack export and import. Item edits, folder membership, and Trash state persisted after a process restart. The pack test used Falcon on both sides. Opening an edited library in Eagle remains a separate check.

The native library test suite reported 803 passes, zero failures, and one ignored measurement. Some optional tests skipped their checks because their fixtures were absent. The suite exercised corrupt metadata recovery and retry after a failed write. The installed Windows app still needs the daily workflow and a multi-file export to Explorer.

### Windows Installer and Ubuntu AppImage Checks (2026-12-06)

A fresh standard account on Windows 11 Pro installed the `c838aa6b` Falcon package. The silent install created the app files, the IFC worker, seven media libraries, the uninstall entry, and the expected shortcuts. Silent uninstall removed the installed files, shortcuts, and entry. An unrelated file and the disposable library survived. The app process started in the SSH session. That session had no visible main window. The desktop workflow, Explorer export, and Eagle reopen still need an interactive desktop.

On the Ubuntu ThinkPad, the `c838aa6b` AppImage mounted through FUSE. The executable in the mount matched the release binary by SHA-256. Falcon opened a seven-item disposable library on a private display and accepted sidebar input. The app closed normally and the mount detached.

### Mac Alpha Workflow and Eagle Reopen (2026-12-06)

The installed `c838aa6b` app in the Apple Silicon macOS 27 guest created and renamed a folder and moved an imported PNG into it. Search, a rating filter, tag and rating edits, Trash and Restore, and normal restart passed. PDF search found the test word on page two. The bundled video advanced through distinct frames. A damaged PDF produced an error and the app stayed usable. Two files dragged to Finder matched the originals by SHA-256. The companion CLI preserved 24 baseline files after an interrupted write. A retry created exactly one folder.

Eagle 4.0.0 opened a disposable copy of that library. It displayed the imported item, its folder, its tag, and its four-star rating. Eagle saved a note. Falcon reopened the copy and displayed the note. All eight original files, item IDs, names, tags, ratings, folder assignments, and import times matched. This run covered the internal Mac workflow. The public handoff still requires minimum-version testing, Developer ID signing, and notarization.

### Ubuntu Alpha Workflow and Library Portability (2026-12-06)

The installed `c838aa6b` Debian package on Ubuntu 24.04.4 used an alternate dpkg root and a private display. The UI created a library, imported a folder and a separate file, created and renamed a folder, and moved an item into it. The names and assignments survived restart. A separate seven-item library retained its edits, restored item, and original file hashes. Search, PDF text search, video playback, a byte-identical export, and errors for damaged or unsupported files passed. A native CLI recovery check interrupted a 392-byte write after 143 bytes. The saved metadata and both originals survived. A retry created one folder.

Falcon exchanged files with Nautilus on X11. The two exported files and the imported file matched their source hashes. Escape and an off-target release copied no files. A separate route through an unresponsive synthetic target produced no copy. On Wayland, a private Weston session verified export to a GTK receiver, cancel and retry, and incoming transfer. A late drop after a folder or library switch did not import a file.

The same seven-item library traveled from Mac to Windows to Ubuntu and back to Mac. Each system used its native `c838aa6b` CLI to open the library and add a nested folder. The seven originals, item IDs, original tags, ratings, assignments, and Trash state matched throughout. Mac and Windows both reopened the returned library with five folders. Eagle 4.0.0 on Mac displayed all three new folder levels and the original item details. The return archive SHA-256 was `30178cad946390f71d2a520d05fb1ac8137b38024592de2031e008fd46821e27`. The Windows Eagle check remains open.

### Ubuntu Package Runtime Dependencies (2026-12-06)

On a clean Ubuntu 24.04 amd64 installation, `c838aa6b` lacked an X11 library that was already on the development ThinkPad. Commit `7d9f8b6a` adds `libxkbcommon-x11-0`, `libxcursor1`, and `libxi6` to the Debian package dependencies. It changes only the Linux package script and release notes. All 31 entries in the installed payload match the previous package by contents, type, mode, and ownership. The main executable SHA-256 is `8fd64559feebbd61703851e5b2fff69f3a49f4e0a44dabfe21e7882aa08a55a0`.

The corrected `.deb` SHA-256 is `10a71bd7292d77e5ca263f4cc174399873e6f156368978522430a94d85764b90`. Default APT installation and installation without recommended packages passed in separate clean Ubuntu 24.04 amd64 environments under emulation on Apple Silicon. A new standard user launched a visible window in each. The minimal test supplied Xvfb and a working Mesa graphics stack. The physical Ubuntu ThinkPad verified the file and folder workflows with the identical app payload. The rebuilt AppImage SHA-256 is `68945973c94988dae2a07726eb05a83a8ccb9d7ca2f098303b9ec56a1c8b375c`. Its FUSE mount on the ThinkPad contained the same executable.

### Common Alpha Candidate (2026-12-06)

All five packages came from commit `7d9f8b6a43539a9d68f9104bed9fba92972f1452`. The following SHA-256 checksums identify the packages used for internal verification.

| Package | SHA-256 |
| --- | --- |
| `Falcon-arm64.dmg` | `90416e2edf98c594a650e820ae838d064bcda4807faf408703a27a1100404ff8` |
| `Falcon-x86_64.deb` | `10a71bd7292d77e5ca263f4cc174399873e6f156368978522430a94d85764b90` |
| `Falcon-x86_64.AppImage` | `68945973c94988dae2a07726eb05a83a8ccb9d7ca2f098303b9ec56a1c8b375c` |
| `Falcon-x86_64-setup.exe` | `81c8ef2f556ca3c471cd19f3abdc2229b553130cf7f1474dd7d8ef7773b3e858` |
| `Falcon-x86_64-portable.zip` | `c8c9aa13f38804c62faee8d8110e70e3eaaf7dd7a50f969c606cc03762c79c4b` |

On macOS, all 39 entries in the app bundle matched the version that passed the desktop and Eagle checks on macOS 27. File contents, permissions, symbolic links, and the ad hoc signature matched.

On a clean Ubuntu 24.04 desktop under emulation, a standard user selected a folder through the GTK dialog and created a library. Falcon reopened that library after a normal exit. The physical ThinkPad tests covered content import, restart, file transfers, and recovery with the same executable.

On the Windows 11 ThinkPad, a fresh standard account installed and removed the final package. The shortcuts and uninstall entry pointed to the installed app. Uninstall removed both and preserved the disposable library and an unrelated file. All 29 application files matched between the installer and the ZIP. FFmpeg passed 40 checks with each package.

The Windows CLI also attempted to create a folder while another process held the library metadata file open without delete sharing. Falcon reported the error. All library files retained their original hashes, and Falcon reopened the library while the handle was open. After the other process released the handle, the same command created exactly one folder.

The installed Falcon app opened a three-page PDF on the physical Windows 11 desktop. Find highlighted the only match for `NEPHRITE` on page two. Ctrl+P opened the print dialog. Escape returned to the same page. This check stopped before print submission.

### Windows Library Workflow (2026-12-06)

The installed app from `7d9f8b6a` created a new library and opened the copy that traveled between the three systems. In the copy, Falcon created a child folder under **Beta Reviewed** and renamed it **Windows Daily Review**. The Windows file and folder dialogs each imported their selected content.

Falcon assigned **Daily Rosette** to the new folder, saved its tag and four-star rating, and found it by name. The item returned from Trash. After restart, Falcon showed nine items and seven folders. The tag view found the restored item with its original folder and rating.

### Windows Eagle Compatibility (2026-12-06)

Eagle 4.0.0 on the ThinkPad opened a copy of the Falcon library from the daily workflow. Eagle showed nine items, seven folders, and the three nested checkpoint folders from the Mac, Windows, and Ubuntu transfer. It also showed the new Windows folder, tag, and four-star rating for **Daily Rosette**.

Eagle saved a note on **Daily Rosette**. The installed Falcon app reopened the copy and displayed the note, folder, tag, and four stars. All nine originals kept their file hashes. Item IDs, names, tags, ratings, folder assignments, and import times matched. Eagle updated modification and index times for the edited item and the unsupported sample.

### Windows Preview and Export (2026-12-06)

The installed Windows app played the six-second VP8 sample with bundled FFmpeg. The video frames and playback position changed. The image viewer enlarged **Beta Azure** around the pointer. A damaged PDF produced a reader error, and Escape returned to the grid. All seven source files retained their original hashes.

**Export to Computer** wrote a 3,398-byte copy of **Beta Azure.png**. Its SHA-256 matched the original. A separate multi-item drag copied two files into Windows Explorer. Both copies matched their sources, and Falcon kept both original items. On the first attempt, the test driver used logical screen coordinates at 150% scaling and selected one item. The successful run used the physical screen coordinates and confirmed both items were selected before the drag.

### Windows PDF Desktop Checks (2026-12-06)

On Windows 11, the installed `7d9f8b6a` app imported a three-page PDF into an empty library. Each page had a different heading and color. Falcon created a 480 × 621 thumbnail, and the grid showed the crimson first page.

From the reader, **Ctrl+P → Save as PDF** wrote three US Letter pages. Each page retained its heading, color, and position in the document. The output SHA-256 was `797dc50d9592bec181172cb6345064988bdbd912dfc14cbc72b4709ea623b733`. Delivery to a printer through the Windows Print Spooler remains untested.

### Windows Dashboard Input (2026-12-06)

The installed `7d9f8b6a` app on Windows 11 imported Dashboard `efde1ec9` from a local folder. Home showed nine recent assets from a disposable library. A mouse click on **Daily Rosette** showed its tag, folder, and four stars in the Falcon inspector. Two Tab presses moved focus to **Beta Azure**. Enter opened that image in the Falcon viewer. **Plugins → Open in New Window → Dashboard** also opened a separate window with all nine assets and the current selection.

## Release Status

The internal alpha passed on Apple Silicon macOS 27, Ubuntu 24.04 x86-64, and Windows 11 x86-64. The five packages came from [candidate `7d9f8b6a`](#common-alpha-candidate-2026-12-06). Each system passed the daily library workflow, previews, original export, and recovery checks. Eagle reopened the shared library on both supported Eagle platforms.

The release target is a daily-use asset manager that opens existing Eagle libraries and preserves their contents. macOS is the first handoff to Storytold. Each operating system needs its own package and workflow checks. The [platform matrix](site/index.html#systems) lists differences by feature.

| Platform | Verified in the development build | Open release checks |
| --- | --- | --- |
| Apple Silicon Mac | Internal alpha passed on macOS 27. The final package contains the app that passed daily use, Finder export, recovery, and the Eagle round trip. | Test the minimum macOS version, sign with Developer ID, and notarize the public package. |
| Ubuntu 24.04 x86-64 | Internal alpha passed. Clean installation, library creation and reopen, daily use on the ThinkPad, recovery, X11 and Wayland transfers, and the library exchange passed. The AppImage mounted through FUSE. | Test other distributions and older glibc versions before extending the support claim. |
| Windows 11 x86-64 | Internal alpha passed on the ThinkPad. The installed app passed daily use, image zoom, PDF search, video playback, damaged-file handling, original export, Explorer copies, and the Eagle round trip. | Code signing remains open for a future release. The public alpha installer is unsigned. |

You can build the internal alpha from [the tested source](https://github.com/claudetoprod/falcon/tree/90650f4f033ceccf0039e00aa6996b5544152a89). The [current alpha release](https://github.com/claudetoprod/falcon/releases/latest) contains all five packages and their checksums. The [Windows 0.1.5 release](https://github.com/claudetoprod/falcon/releases/tag/windows-v0.1.5) records the upgrade from the November installer.

### Installer Publication

CI tests each push to `main` on macOS, Windows, and Linux. When the build inputs differ from the latest complete release, native runners build the DMG, Windows installer, portable ZIP, AppImage, and Debian package. The runners check the packaged files and report failures in the same CI run.

After all five packages pass, CI publishes them with their SHA-256 checksums in one GitHub release. Its tag identifies the CI run and source commit. The application version includes the build number. A failed build leaves the previous complete release available. [Release history](https://github.com/claudetoprod/falcon/releases)

### Development Verification (2026-12-05)

On macOS 27.0, the Apple Silicon disk image at `ec1d7e65` passed the three-page PDF reader workflow. Next and Previous, zoom, search, a separate preview window, and Save as PDF worked. The output kept searchable text. The same package passed Search by Image copy, save, and cancel checks with an inert URL receiver. It made no provider request and uploaded no image.

The earlier Apple Silicon package at `adbda4d9` passed import, organization, search, preview, trash, restore, export, and reopen checks. CLI recovery tests also preserved library data after interrupted writes. Eagle 4.0.0 stopped at its first-run **No Network** screen. The test could not check an Eagle edit or library reopen in Eagle. Falcon reopened the same library and retained the expected item, folder, and tag.

On Ubuntu 24.04.4, the `ec1d7e65` `.deb` passed the packaged media workflow and Dashboard checks. It played a generated VP8 WebM with FFmpeg from the package. The extracted AppImage showed the grid. The `.deb` and AppImage payloads passed artifact checks, and the seven FFmpeg and dav1d libraries matched the prior package prefix. Their SHA-256 values were `073c727326aa5e1c4aa9f727e49251b90a4fd98c94b839dab22d13609c693bf2` for the `.deb` and `5627cec9b747c3194975d68a01910190d93136c6024f0a86b6b6d547ffb1e8a4` for the AppImage. The test did not install the `.deb` or use AppImage FUSE. The package requires glibc 2.39, so it does not establish broader Ubuntu support.

A private Xvfb run of the `ec1d7e65` packaged `.deb` opened a generated two-page PDF. Page two showed `SECOND PAGE ORCHID`. Zoom reached 136%. Search for `ORCHID` found one highlighted match. Print-to-file with page two and landscape passed only in the debug build, not the package. The PDF checks passed 38 of 38 contracts, and the library preview test passed 1 of 1.

On Windows, the hosted PR #30 workflow passed. The shared PDF reader source passed `cargo check`, strict crate Clippy, and a library build for `x86_64-pc-windows-msvc` on feature branch `d52ae38`. The earlier check of `1923f3ff` used the PDF fallback. The integrated reader at `232362b` passed a library build for the same Windows target. The Windows test host showed online in Tailscale, but SSH timed out. No installed Falcon candidate was available, so no native app, reader, print, or library workflow was tested.

### Common Handoff Checklist

For each platform release candidate:

1. Record the exact commit, operating system, architecture, package hash, and signature state.
2. Use a disposable copy of the same Eagle library. Import, organize, search, preview, export, quit, and reopen Falcon. Compare original files, tags, folders, and item records.
3. Interrupt a save or import, reopen the library, retry the edit, and check the original files and library records.
4. Test each platform's viewers and desktop integrations. Reopen the same library copy in Eagle and compare its original files, tags, and folders. Sign and notarize the public Mac build before handoff.

Dashboard adapts Eyestetix's Home design as an independent plugin. Falcon displayed the same 47 assets and four pins in the Mac and Ubuntu X11 test libraries. In a macOS guest, the installed build showed the inspector, opened the item menu, and honored the preview preferences. A folder assignment persisted after restart. On the Ubuntu laptop, a drop added the selected items to a sidebar folder and preserved their existing memberships. Escape canceled the drag, and the next drag succeeded. On Windows, a mouse click updated the inspector, and Tab and Enter opened a different image in the viewer. [Windows Dashboard input](#windows-dashboard-input-2026-12-06) [Plugin and screenshot comparison](https://github.com/claudetoprod/falcon-dashboard#home-dashboard-comparison) · [Original proposal](https://github.com/claudetoprod/falcon/pull/24)

## Eagle Feature Coverage

The Mac reference checklist reports 908 implemented features and seven accepted differences. It lists 31 online or plugin items separately. A separate row records the desktop PDF reader checks on Windows and Linux. These counts describe the implementation. The [format sample inventory](FORMATS.md#format-sample-coverage) covers 103 of 124 extensions, including small fixtures and aliases. Visual fidelity and release readiness require the checks below.

- **Library:** reads and writes Eagle-format libraries, byte-identical on round trips, with backups, restore, duplicate detection, `.eaglepack` import and export, a watched import folder, reloading on outside changes and sync conflict detection.
- **Import:** thumbnails and colour palettes, folders with their structure, links, paste, drag and drop, screen capture and background imports.
- **Organise:** folders, smart folders, tags and tag groups, Quick Access, ratings, notes, comments, trash, batch editing, undo and a tag picker.
- **Search:** keyword syntax, typo tolerance, the filter bar, saved filters, colour similarity search and sorting.
- **Browse:** four layouts, marquee selection, hover previews that play the file itself, themes and a native menu bar.
- **Viewers:** images at full resolution, GIF and animated WebP and AVIF, video with an FFmpeg fallback that includes AV1 and keeps the pitch at other speeds, audio, fonts, a text editor, the PDF reader with its tools and its layer tree, interactive 3D with textures, full IFC through web-ifc, PSD and AI at full resolution, and live web pages and MHTML.
- **File formats:** exactly Eagle's set, listed in [FORMATS.md](FORMATS.md).
- **AI:** on-device AI Search, AI Models with Eagle's eight providers (tested for real on Ollama only), AI steps in Actions and a local MCP server, none of them yet seen on screen.
- **App:** preferences panes, localisation into ten languages, sound effects, Actions and Export in Format built into the app, the local HTTP API and the command-line tool.

## macOS Release Milestones

The first release target is a Mac asset manager that can replace Eagle for daily work with an existing library.

### Mac Handoff to Storytold

A tester installs a versioned Falcon disk image on a clean supported Mac and opens a copy of a real Eagle library. The tester imports, organizes, searches, previews, and exports assets, then quits and reopens Falcon. The tester interrupts a save, opens the library again, and retries the edit. The same copy must open in Eagle with the expected original files, tags, and folder assignments.

The handoff includes the disk image, the source commit, and a record of the results and agreed differences. An unresolved crash or data-loss defect in these workflows blocks the handoff. Windows and Linux use separate release checks. On Linux, check the same libraries against the Mac reference because Eagle has no Linux build.

1. **Library recovery.** Interrupt a save, reopen the library, and retry the edit. Check originals, item records, folders, tags, and the modification index. Repeat during an import and during a batch of edits that touches several files.
2. **Preview fidelity.** Start with the real files listed in [FORMATS.md](FORMATS.md). Compare embedded previews, dimensions, orientation, and playback. Record which formats use a sample, a stand-in, or a fallback.
3. **Desktop workflows.** Exercise import, tagging, search, folder moves, trash and restore, preview, and export in the macOS app. Include a library switch during background work and a file that the previewer cannot open.
4. **Distribution.** Test the packaged build and its bundled media libraries on a clean Mac. Record the architecture, macOS version, known differences, and any crashes or hangs. Sign and notarize the public build.

For the folder check, create a top-level folder from the sidebar **+** menu. Use the folder menu and the keyboard to create a sibling and a subfolder. Rename one folder, cancel another rename, and undo and redo the last edit. Assign an asset to the subfolder, quit, and check the tree and the original file after restart. Repeat the save with an unavailable destination, restore access, and retry. Check for duplicate folders and for changes to the original files. Run the desktop check on each supported operating system.

The New Folder command at `3f49f38c` froze on Ubuntu and in a headless Mac desktop test. The corrected Mac test created a folder, named it, and read its name from disk. On Ubuntu, the sidebar menu created a top-level folder and a subfolder. Undo, redo, and restart also passed. A folder made from 47 selected assets retained all assignments and original file hashes after restart. The Windows desktop check is open.

On Apple Silicon, the CLI preserved the previous library metadata after a short write and after process termination during a write. The library opened again, and a second save succeeded. A separate test stopped Falcon after it published an imported item but before it flushed the index. The library reopened with the original and its item record.

A further test stopped a tag rename after Falcon wrote the first of 1,000 item records. The library reopened with one new tag and 999 old tags. After a retry, all 1,000 records had the new tag and every index timestamp matched its item record. The files and their folder assignments stayed intact. The same checks passed in an uninterrupted control.

Windows and Linux can use the same library and recovery checks. Record platform-specific viewer and desktop results on the commit tested. When reviewing contributions, use the [contribution guide](CONTRIBUTING.md) to distinguish a bug in these workflows from a proposal that expands the product.

## Linux Release Checks

Build the Linux desktop app and CLI from the same commit as the Mac candidate. Open a copy of the same library on both systems. Check that originals, tags, folders, and previews survive import, edits, export, and reopen. Run the recovery tests on Linux. Use the shared Rust implementation for changes to the library or user interface.

Test each Linux integration through the action that needs it. This includes document previews, media playback, the file manager, and plugin windows. Test the packaged binaries and their bundled FFmpeg libraries on a supported Linux distribution before release.

On Ubuntu 24.04 x86-64, the desktop app at `fc68c4c3` opened a 47-item library on a private display. It opened an original image from the grid, returned to the grid, and quit normally. The Mac and Linux CLIs also exchanged an Eaglepack in both directions. The original JPEG, its preview, and its Unicode tags and folder name survived both transfers.

## Shared PDF Reader

Falcon uses the same PdfCraft v0.23.2 renderer and egui reader on macOS, Linux, and Windows. The main reader supports page navigation, text search and selection, password prompts, outlines, embedded attachments, and layer controls. The renderer also draws the first page for grid thumbnails.

The print dialog uses the selected pages and layers. Select **Save as PDF** to export the sheets, or choose a system printer. Falcon uses CUPS on macOS and Linux, and the Windows Print Spooler on Windows. [PDF reader guide](docs/src/app.md#pdf-viewer)

**2026-12-05.** The Apple Silicon package at `ec1d7e65` passed page navigation, zoom, search, a separate preview window, and Save as PDF in macOS 27.0. The Ubuntu packaged `.deb` at the same commit passed page navigation, zoom, and search. Print-to-file passed only in the debug build. The Windows implementation passed MSVC check, strict crate Clippy, and a library build on feature branch `d52ae38`. The integrated reader at `232362b` passed the MSVC library build. Native Windows GUI and print tests remain open.

## Left

The Mac checklist records the following differences from Eagle. Some workflows still need desktop tests. The [platform matrix](site/index.html#systems) lists additional gaps on Linux and Windows.

- **File ▸ New… templates:** Sketch, Photoshop, Illustrator, text, Word, Excel, PowerPoint and XMind documents are written by falcon. Keynote, Pages, Numbers, XD and MindNode are listed but disabled: closed formats, deferred by the user's decision ([FORMATS.md](FORMATS.md) says why for each).
- **3D:** the normal, bump and emissive maps and alpha blending are drawn and pass tests, but weren't compared with Eagle, by the user's decision. A few rare IFC shapes are skipped, as in web-ifc itself.
- **Preview and color limits.** QuickLook renders PPT, PPTX, POTX, and PostScript-only Illustrator files up to 8,192 pixels. EPS files need an embedded preview when the system has no EPS renderer. Falcon clips colors outside sRGB. In a separate preview window, zoom can request original image tiles or a new render of the visible region.
- **Vibrancy:** with the preference on (off by default), menus and boxes are translucent and only the Preferences and Collect windows get a real blur of the desktop; Eagle blurs behind its in-window menus too.
- **Differences by design or by platform:** falcon's own font folder, tasks that keep running when you switch libraries (with a warning first), and decoders that only exist on macOS, so Linux and Windows go without them for now.
- **Not yet checked on screen:** the switch warning, the screenshot notice with a real pointer, right-click Remove in the folder picker, and ⇧⌘J. Hover video's picture and the grayed web and 3D panes have been seen working; its sound and the blank documents in their own apps haven't been checked and aren't planned to be.
- **Left out by decision:** a GPU acceleration switch, as falcon has only one graphics backend.
- **Translation:** the nine translations need review by fluent speakers.

## Later

- **Plugins.** The Plugins menu imports local window projects. The Dashboard uses this interface. Search by Image is a separate optional plugin in development. The Plugin Center and other plugin types are later milestones. [Plugin scope](PLUGINS.md)
- **Out of scope:** a GPU acceleration switch, Eagle's script and inject features, and every online feature.
- **Formats beyond Eagle's set:** listed at the end of [FORMATS.md](FORMATS.md) and not planned.
- **Linux:** the macOS-only parts still to bring over: web views, screen capture, HEIC, AVIF animation and JPEG XL decoding, QuickLook's thumbnails, Open With's app list, the tray icon and notifications. macOS stays the primary platform; Linux must always build and pass its tests.
- **Windows:** The shared PdfCraft reader passed 48 native checks on the ThinkPad. The installed app displayed a first-page thumbnail, found text in the reader, and saved a three-page PDF. Physical printer output remains untested. Other gaps include web views and page screenshots, screen capture, HEIC, AVIF animation and JPEG XL decoding, QuickLook's thumbnails, the tray icon, global hotkeys, the share sheet, system notifications, opening files from File Explorer and `eagle://` links, Touch ID, the login item, transparency effects and iCloud handling. Cloud AI providers can't take an API key, since keys are kept only in the macOS Keychain; local models are unaffected. Open With shows the system's Open With window, not a list of apps, and revealing several files shows only the first in each folder. Only Windows 11 has been tried, and the build is for 64-bit Intel and AMD, not ARM. Windows must always build and pass its tests.
- **Releases:** a macOS build signed with a Developer ID and notarised, which macOS opens without asking; today's is signed ad hoc only. A signed Windows installer: today's isn't code-signed, so SmartScreen warns on first run. A download for Intel Macs: the .dmg is for Apple Silicon only.
