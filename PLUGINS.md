# Plugins

Falcon accepts local Eagle window plugins and native Falcon footer plugins. Authors can distribute plugins independently. Extract the author's ZIP file or clone the project, then import the folder that contains `manifest.json`. Falcon remembers the folder. A window plugin opens in its own window by default. [Local window plugins](docs/src/app.md#local-window-plugins)

Dashboard is an independent plugin that adapts Eyestetix's design for recent imports, pinned folders, and mosaic covers. Its manifest includes `"falcon": { "placement": "home" }`. Falcon uses this extension to put Home between the sidebar and the inspector. Select **Plugins → Open in New Window → Dashboard** for a separate window. Native Wayland uses the separate window. [Dashboard source and screenshots](https://github.com/claudetoprod/falcon-dashboard#home-dashboard-comparison) · [Original Dashboard proposal](https://github.com/Eyestetix/falcon/tree/8635af301bbe64cc469bbef076a44b986224c1ef)

Desktop checks cover embedded Home on macOS, Ubuntu X11, and Windows 11. On Windows, a mouse click selected an asset in the Falcon inspector. Tab and Enter opened another asset in the Falcon viewer. The separate Dashboard window displayed the same library and selection. [Windows Dashboard input](ROADMAP.md#windows-dashboard-input-2026-12-06)

## Native Footer Plugins

A footer plugin adds a bar below the grid or viewer. Falcon draws the bar from the project’s `manifest.json`. The project needs no script, HTML file, or separate window. The footer has no access to the library files. [Breadcrumbs](docs/src/app.md#breadcrumbs) adapts the path bar from Eyestetix’s Falcon PR #19.

The manifest specifies the order and behavior of the segments. This example shows a path with clickable folders and the name of the open item.

```json
{
  "id": "example.path",
  "name": "Path",
  "version": "1.0.0",
  "falcon": {
    "placement": "footer",
    "footer": {
      "segments": [
        { "source": "scopePath", "navigate": true },
        { "source": "viewerItem" }
      ],
      "separator": "chevron",
      "height": 24,
      "maxLabelWidth": 400
    }
  }
}
```

Use at least one source and specify each source only once. The `scopePath` source shows the current view or its folder path. Only this source accepts `"navigate": true`. By default, a segment has no action. The `viewerItem` source shows the item name only while the viewer is open. Falcon omits names that a folder lock protects.

Use `chevron` or `slash` for the separator. Set `height` to 20–40 logical points and `maxLabelWidth` to 40–600 logical points. Omit `main` for a footer project. Use **Plugins → Import Local Project…** to register the folder. Falcon can display one footer at a time.

## Search by Image

[Search by Image](https://github.com/claudetoprod/falcon-search-by-image) is an optional plugin. Use a Falcon build with image handoff support. [Installation and use](docs/src/app.md#search-by-image)

Falcon opens the chooser for one eligible image in the item menu. The plugin prepares the image locally and opens the provider in your default browser when you select its action. The provider receives the image when you paste or upload it on the provider's page.

macOS and Ubuntu 24.04 X11 tests passed image copy, image save, and cancellation. The copied and saved pixels matched the source fixtures. Local test openers verified the Bing and Google URLs. The Ubuntu check also covered project import and the item menu.

| Provider | Chooser action | Browser action |
| --- | --- | --- |
| Bing Visual Search, TinEye, SauceNAO | Copy Image and Open Browser | Paste the image into the provider's image search page. |
| Google Lens, Yandex Images | Save PNG and Open Browser | Select the saved PNG with the provider's upload control. |

## Supported Window API

A window project needs a `manifest.json` with an ID, name, version, and local HTML entry in `main.url`. Falcon reads the entry when you launch the plugin. It supplies the Eagle lifecycle callbacks and a limited library API. Plugin code can read visible items and folders and ask Falcon to navigate. The library remains responsible for edits and access checks. An image handoff project can request a local preview and pass the selected image to a clipboard or save action after a user click.

| Plugin operation | Falcon behavior |
| --- | --- |
| Read the library | `eagle.library.info()` supplies folders, smart folders, pins, and an opaque library identity. |
| Browse items | Item queries return metadata for visible items. `eagle.item.open(id, {window: true})` opens the preview. |
| Show thumbnails | Dashboard requests a thumbnail by item ID on Falcon. In Eagle it uses the item's standard thumbnail URL. |
| Browse folders | `eagle.folder.open(id)` opens a regular folder. A smart folder's `getItems()` supplies its matching items. |
| Save plugin settings | Each project has local storage for its own settings. |

The JavaScript API applies to local window projects. Eagle also supports inspector panels, format providers, background services, packaged plugins, and a Plugin Center. Those capabilities are outside the current Falcon implementation. Some Eagle plugins also need Electron or Node.js. The following inventory records Eagle's wider plugin features.

## Built-In Features

Falcon has its own built-in versions of six of Eagle's plugins: Actions (`ai-action`, including its AI steps), Export in Format (`custom-export`), Combine Images (`combine-images`), Eagle MCP (`mcp-server`), AI Models (`ai-sdk`) and AI Search (`ai-search`). None of them needs the plugin platform below.

## The plugin platform

These are what any plugin needs:

| Piece | What it does in Eagle |
| --- | --- |
| Plugin types | Window plugins (their own window), inspector plugins (a panel in the inspector), format plugins (thumbnails and a viewer for extra file types) and background-service plugins |
| Plugin API | The JavaScript API plugins call to read and change the library, items, folders, tags and the window |
| Plugin Center | Browse, search, sort, install, update, disable and uninstall plugins |
| Install from a file | Opening a `.eagleplugin` file installs it |
| Plugins button and menu | The toolbar Plugins button, the P key, and Plugin ▸ recent plugins in the item menu |
| Viewer integration | Pinned plugins and a plugin button in the viewer toolbar, and a middle click that opens the plugin panel |
| Unsupported formats | The cannot-preview page suggests a format plugin from the Plugin Center |
| Plugin shortcuts | Keys assigned to plugins in Preferences ▸ Shortcuts |
| Middle-button setting | Preferences ▸ Controls can set the middle button to run a plugin |
| Developer tools | Create a plugin from a template, import a local project, pack, publish, reload and DevTools |

## First-party plugins Eagle's app integrates

Eagle's app has built-in hooks for these specific plugins, found by their plugin ids:

| Plugin id | Feature | Where it appears in Eagle | Needs a network |
| --- | --- | --- | --- |
| `ai-action` | Actions: saved multi-step edits (add or remove tags and folders, set a rating) run on a selection with one shortcut | The Actions menu, the toolbar lightning button, G, and each action's own shortcut. The app reads `<library>/actions.config.json` for the list | No |
| `combine-images` | Combine Images: merge several selected images into one | Item menu, Edit ▸ Edit Image, ⇧⌘M | No |
| `custom-export` | Export in Format: convert and resize on export | Item menu ▸ Export | No |
| `eagle-plugin-search-by-image` | Reverse image search on Google, Bing, Yandex, TinEye and SauceNAO | Item menu ▸ Search by Image | Yes |
| `ai-search` | AI Search: semantic text search ("black cat") and similar-image search, on the device after a model download | The toolbar AI Search button, the search box's camera icon, Visual Match, the AI Search preferences pane and the `aiSearch/*` API routes | Model download |
| `ai-sdk` | AI Models: shared API keys and model settings for AI plugins (OpenAI, Anthropic, Gemini and others) | The AI Models preferences pane | Yes |
| `mcp-server` | Eagle MCP: a Model Context Protocol server so AI assistants can use the library | The Eagle MCP preferences pane | No (local server) |

Eagle's video player also has an internal component called `eagle-notes` that shows timed comments. It isn't an Eagle plugin, and falcon already has timed video comments.

## Falcon Implementations

| Plugin | Falcon plan |
| --- | --- |
| `combine-images` | Local image processing (falcon's Combine Images already does this) |
| `custom-export` | Local conversion and resizing (falcon's Export in Format already does this) |
| `ai-action` | Local rule steps (tags, folders, rating). AI steps such as auto-tagging go through AI Models below |
| `mcp-server` | A local server on localhost built on falcon's HTTP API, for assistants on the same Mac |
| `ai-search` | An on-device image and text embedding model with an open licence, run on the GPU through a Rust ML library such as `candle`. Only the one-off model download uses the network |
| `ai-sdk` | API key settings for the same providers Eagle accepts (below) |
| `eagle-plugin-search-by-image` | The optional Search by Image project prepares a single image for manual search in the browser. Falcon AI Search finds similar images within the library. |

### AI Models (`ai-sdk`)

This is one settings pane where you add AI providers once. Every AI feature in falcon then uses them through one shared interface, as Eagle's AI plugins share its `ai-sdk`. It accepts the same eight providers as Eagle's plugin (from Eagle's plugin developer documentation):

| Provider | Id | Kind | Settings |
| --- | --- | --- | --- |
| OpenAI | `openai` | Cloud | API key; base URL optional |
| Anthropic | `anthropic` | Cloud | API key; base URL optional |
| Google Gemini | `google` | Cloud | API key; base URL optional |
| DeepSeek | `deepseek` | Cloud | API key; base URL optional |
| Tongyi Qwen | `tongyi` | Cloud | API key; base URL defaults to DashScope's OpenAI-compatible endpoint |
| Ollama | `ollama` | Local | No key; base URL defaults to `http://localhost:11434/v1` |
| LM Studio | `lmstudio` | Local | No key; base URL defaults to `http://localhost:1234/v1` |
| OpenAI-compatible | `openai-compatible` | Custom | Base URL required; API key optional |

How it would work in falcon:

- **Settings:** Preferences ▸ AI Models lists the providers. Each has a key field, a base URL, a Verify button that checks the key, and a model list fetched from the provider. You can also choose a default chat model and a default image (vision) model, as in Eagle.
- **Model names:** models are named `provider::model`, for example `anthropic::<model id>`, as in Eagle.
- **Key storage:** API keys go in the macOS Keychain, never in the library, falcon's settings file or logs.
- **Shared interface:** one internal module offers generate text, stream text, generate structured output (to a JSON schema), and image input through messages. Each falcon AI feature (auto-tagging and descriptions in Actions, captions, the MCP server) calls this module. None of them handles keys itself.
- **Network:** nothing is sent anywhere until you add a provider. Cloud providers receive only what a feature sends for the items you run it on. Ollama, LM Studio and a local OpenAI-compatible server keep everything on the Mac.
- **Format compatibility:** the provider ids, settings and `provider::model` names match Eagle's, so the setup reads the same in both apps. Falcon keeps its own copy and never touches Eagle's plugin data.

## Community plugins

The Plugin Center also offers community plugins that aren't in Eagle's code. A local window project can run when it uses the APIs listed above. Compatibility with a particular plugin needs a check with that project.

## Notes on falcon today

- Falcon has its own Actions (panel, editor, per-action shortcuts, Actions menu, toolbar button, G), built into the app. They are stored in falcon's app data for each library. Falcon never reads or writes Eagle's `actions.config.json`.
- Falcon has its own Export in Format (⇧E): JPG, PNG or WebP, with quality and size. In Eagle this is the `custom-export` plugin.
- Falcon has its own Combine Images (⇧⌘M): several selected images laid out in a row, a column or a grid and saved as a new PNG item. In Eagle this is the `combine-images` plugin, which isn't installed here, so falcon's dialog is its own design.
- Falcon has its own Eagle MCP, AI Models and AI Search, described in the app chapter of the docs. AI Search uses `laion/CLIP-ViT-B-32-laion2B-s34B-b79K`, because `openai/clip-vit-base-patch32` states no licence on its model page and has no safetensors on its main branch.
- Falcon's typo-tolerant search is its own feature, separate from AI Search.
- The HTTP API answers Eagle's routes, including `aiSearch/*`, whose reply shapes are falcon's reading of their names.
