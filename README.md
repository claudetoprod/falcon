<p align="center">
  <img src="docs/brand/falcon-icon-256.png" width="128" height="128" alt="Falcon app icon">
</p>

<h1 align="center">Falcon</h1>

<p align="center">
  <b>An open-source asset manager for everyone, written in pure Rust.</b><br>
  Collect, tag, search and browse images, PDFs, fonts and videos in one library,<br>
  in a native app that is free, offline and yours.
</p>

<p align="center">
  <img alt="100% Rust" src="https://img.shields.io/badge/100%25-Rust-b7410e?style=flat-square&logo=rust">
  <img alt="macOS" src="https://img.shields.io/badge/macOS-native-2f7bf5?style=flat-square&logo=apple">
  <img alt="Windows" src="https://img.shields.io/badge/Windows-x86--64-2f7bf5?style=flat-square&logo=windows">
  <img alt="Linux" src="https://img.shields.io/badge/Linux-x86--64-2f7bf5?style=flat-square&logo=linux">
  <img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-3a3a3a?style=flat-square">
  <a href="#status"><img alt="Public release: early alpha" src="https://img.shields.io/badge/public%20release-early%20alpha-d69e2e?style=flat-square"></a>
</p>

<p align="center">
  <a href="https://claudetoprod.github.io/falcon/"><b>Website</b></a> ·
  <a href="https://claudetoprod.github.io/falcon/book/">Documentation</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="FORMATS.md">Formats</a> ·
  <a href="PLUGINS.md">Plugins</a>
</p>

<br>

<p align="center">
  <img src="docs/images/falcon-hero.jpg" alt="Falcon showing a library of public-domain paintings in the Waterfall layout, with Seurat's A Sunday on La Grande Jatte selected and its palette, notes, tags and properties in the inspector" width="100%">
  <br>
  <sub>A library of public-domain paintings in the Waterfall layout, with the inspector open on the selected work.<br>
  <i>A Sunday on La Grande Jatte — 1884</i>, Georges Seurat, 1884–86</sub>
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#get-started">Get started</a> ·
  <a href="#under-the-hood">Under the hood</a> ·
  <a href="#status">Status</a> ·
  <a href="#license">License</a>
</p>

<br>

<table>
  <tr>
    <td width="25%" valign="top">
      <h3>📥 Collect anything</h3>
      Drag files in, paste with ⌘V, or open files with the app. Thumbnails and colour palettes are made for you. Falcon handles exactly Eagle's set of file formats, listed in [FORMATS.md](FORMATS.md). PDF, PSD, AI, HEIC, RAW and video come in with thumbnails from macOS QuickLook where it helps, and screen capture is built in.
    </td>
    <td width="25%" valign="top">
      <h3>🗂️ Organise your way</h3>
      Nested folders, tags, smart folders, ratings, notes and Quick Access. Edit tags across hundreds of items at once, and rename or merge tags across the whole library.
    </td>
    <td width="25%" valign="top">
      <h3>🔎 Find it again</h3>
      Search by keyword with AND, OR and NOT, filter by colour, shape, type and rating, or find images by colour similarity.
    </td>
    <td width="25%" valign="top">
      <h3>⚡ Native and fast</h3>
      Written in Rust with egui. No Electron; only live web pages use the system web view. Thumbnails decode on worker threads, and 40 large images import in under three seconds.
    </td>
  </tr>
</table>

<br>

## Features

Every screenshot here is the real app at work on public-domain art. The credits are in [ATTRIBUTION.md](ATTRIBUTION.md).

Watch the Ubuntu alpha in use. [Folder organization](https://claudetoprod.github.io/falcon/#demo-organize) · [Asset search](https://claudetoprod.github.io/falcon/#demo-search) · [Artwork preview](https://claudetoprod.github.io/falcon/#demo-browse)

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/falcon-color.jpg" alt="The filter bar with a colour filter showing four sea paintings" width="100%">
      <br>
      <sub>A colour filter finding the sea paintings.</sub>
      <h3>Search by colour</h3>
      Every image gets a dominant-colour palette when it is imported. Pick a colour, or click a swatch in the inspector, to find images with that colour, sorted by how close they are (CIEDE2000). Combine it with tags, folders, shape, rating, type, notes and URL filters.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/falcon-viewer.jpg" alt="Monet's The Beach at Sainte-Adresse open in the viewer, between the sidebar and the inspector" width="100%">
      <br>
      <sub>The viewer, between the sidebar and the inspector.<br><i>The Beach at Sainte-Adresse</i>, Claude Monet, 1867</sub>
      <h3>A viewer that keeps up</h3>
      Zoom around the pointer, pan, fit or show actual size, and step through the library with the arrow keys. Animated GIFs play, and PSD and AI files can render at full resolution. macOS, Linux, and Windows share a PDF reader with search, text selection, and print. Video (with an FFmpeg fallback that includes AV1), audio, fonts, text, 3D models with textures, IFC and web pages have viewers too.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/falcon-batch.jpg" alt="Three Monet paintings selected, with the inspector showing their shared tags and actions that apply to all of them" width="100%">
      <br>
      <sub>Editing three selected works at once.</sub>
      <h3>Edit in bulk</h3>
      Select many items to add or remove tags, file them into a folder, rate them or move them to the Trash in one step. Drag items onto any folder, or out of the window into Finder, Figma or Photoshop.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/falcon-tags.jpg" alt="The tags page listing every tag with its item count, grouped by letter" width="100%">
      <br>
      <sub>The tags page.</sub>
      <h3>Tags you can manage</h3>
      See every tag with its count, star the ones you use most, and rename, merge or delete tags across the library. Smart folders gather items that match rules on name, tags, type, colour, rating, size or date.
    </td>
  </tr>
  <tr>
    <td colspan="2" valign="top">
      <img src="docs/images/falcon-justified.jpg" alt="Paintings arranged in the Justified layout, in rows of equal height" width="100%">
      <br>
      <sub>The Justified layout.</sub>
      <h3>Four ways to browse</h3>
      <b>Waterfall</b> keeps each image's shape in balanced columns, <b>Justified</b> fills rows edge to edge, <b>Grid</b> shows tidy square cards, and <b>List</b> lists type, size, dimensions and dates. The zoom slider works in every layout.
    </td>
  </tr>
</table>

## Get started

On an Apple Silicon Mac or x86-64 Linux, run the terminal installer to install the latest public release for your account.

```sh
curl -fsSL https://claudetoprod.github.io/falcon/install.sh | bash
```

The installer checks the package against the SHA-256 checksum for the same release. [Installer source](site/install.sh)

**On a Mac with Apple Silicon,** [download the .dmg](https://claudetoprod.github.io/falcon/#mac), open it and drag Falcon to Applications. Falcon isn't notarised, so the first time you open it, click Open Anyway in System Settings ▸ Privacy & Security; the download page lists the other ways.

**On 64-bit Windows,** close Falcon and run the [0.1.5 installer](https://claudetoprod.github.io/falcon/#windows). It installs for your account and keeps your libraries. Windows 11 lists Falcon 0.1.5 under **Settings → Apps → Installed apps**. You can also extract the [portable ZIP](https://claudetoprod.github.io/falcon/#windows-portable) and run `Falcon\falcon-app.exe`. Both packages are unsigned.

**On x86-64 Linux,** download the [AppImage](https://claudetoprod.github.io/falcon/#linux) or the [.deb package](https://claudetoprod.github.io/falcon/#deb). The Linux checks cover Ubuntu 24.04.

Local plugin windows on Linux require WebKitGTK 4.1. On Debian or Ubuntu, install `libwebkit2gtk-4.1-0` to use these windows. Falcon can open a library without this package. On Windows, plugin windows use the Microsoft Edge WebView2 Runtime.

**To build it,** you need Rust 1.95 or newer. On Debian or Ubuntu, also run `sudo apt install pkg-config libasound2-dev`. Install `libwebkit2gtk-4.1-dev` to build the Linux plugin window helper. Video on Linux needs FFmpeg from `scripts/build-ffmpeg.sh`, which also takes `nasm`, `zlib1g-dev` and `python3-venv`. On Windows, use Rust for MSVC with Visual Studio's C++ build tools, and run the two scripts in an MSYS2 UCRT64 shell; the download page lists the packages.

```sh
git clone https://github.com/claudetoprod/falcon
cd falcon
cargo run --release -p falcon-app          # choose or create a library on first launch
scripts/bundle.sh                          # macOS: build target/release/Falcon.app
scripts/package-macos.sh                   # macOS: build the .dmg in target/macos
scripts/package-linux.sh                   # Linux: build the AppImage and .deb in target/linux
scripts/package-windows.sh                 # Windows: build the installer and portable zip in target/windows
```

On Linux, run `cargo build --release -p falcon-plugin-window` before you open a plugin window from a release build.

The `falcon` command-line tool creates a library, imports files into it, describes it and serves its HTTP API:

```sh
cargo run -p falcon -- new ~/Pictures/Inspiration.library
cargo run -p falcon -- import ~/Pictures/Inspiration.library photo.jpg --tag moodboard
cargo run -p falcon -- info ~/Pictures/Inspiration.library
cargo run -p falcon -- serve ~/Pictures/Inspiration.library     # local HTTP API on 127.0.0.1:41596
```

## Under the hood

| Crate | What it does |
|---|---|
| `falcon-library` | The library format: loading and byte-identical saving, import, thumbnails (WebP), colour palettes (median cut), editing, search, smart folders |
| `falcon-server` | A local JSON HTTP API for scripts and tools, also built into the app |
| `falcon-video` | Video playback and frame decoding through macOS's AVFoundation, falling back to `falcon-ffmpeg`, used by the app's viewer |
| `falcon-ffmpeg` | The fallback video decoder and player over an LGPL FFmpeg opened at run time |
| `falcon-pdf` | PDF pages, text, search, selection and print through PdfCraft v0.23.2 on macOS, Linux, and Windows |
| `falcon-clip` | AI Search: on-device CLIP embeddings through candle, the model's download, the index and its worker |
| `falcon-app` | The desktop app, drawn with egui |
| `falcon-plugin-window` | The native window for a local HTML plugin |
| `falcon` | The command-line tool |

- **Plain files:** a library is a folder of plain files: one `metadata.json` per item, next to the original file and its thumbnail. There is no database to corrupt, and you can back a library up with any copy tool.
- **Eagle libraries:** falcon reads and writes the Eagle library format, so existing Eagle libraries open in falcon unchanged.
- **Documentation:** [the book](https://claudetoprod.github.io/falcon/book/) explains each part, and [the API docs](https://claudetoprod.github.io/falcon/book/api/falcon_library/index.html) cover the crates.

## Status

Windows users can download the [0.1.5 alpha](https://github.com/claudetoprod/falcon/releases/tag/windows-v0.1.5). The Mac and Linux downloads are the earlier [0.1.4 alpha](https://github.com/claudetoprod/falcon/releases/tag/v0.1.4). Candidate `7d9f8b6a` passed internal alpha on Apple Silicon macOS 27, Windows 11 x86-64, and Ubuntu 24.04 x86-64. On each system, Falcon kept library edits after restart and exported files that matched the originals byte for byte. Eagle reopened the edited library on macOS and Windows. The [release status](ROADMAP.md#release-status) lists the checks and remaining release work.

The [feature map](PARITY.md) compares Falcon with Eagle 4.0.0. The [format inventory](FORMATS.md) lists file support, and the [plugin guide](PLUGINS.md) describes local window plugins. Actions and Export in Format are built in. Back up your library before you try Falcon. Edit a library in one app at a time.

Falcon is an independent project. It is not affiliated with, endorsed by or sponsored by Eagle or its developers. "Eagle" is a trademark of its respective owner and appears here only to describe file-format compatibility.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Unless you explicitly state otherwise, any contribution you submit for inclusion in this work, as defined in the Apache-2.0 license, is dual licensed as above, without any additional terms or conditions.
