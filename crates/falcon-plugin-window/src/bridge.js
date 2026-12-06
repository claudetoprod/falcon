(function (entry, token, storageEntries, storageLimit, manifest, initialGeneration, initialLibrary, inline) {
    "use strict";

    const page = new URL(location.href);
    page.hash = "";
    if (window.top !== window || page.href !== entry) return;
    const plugin = Object.freeze({ manifest, path: new URL("/", entry).href });

    const post = window.ipc.postMessage.bind(window.ipc);
    const encode = JSON.stringify;
    const send = message => post(encode({ ...message, token }));
    const callbacks = {
        create: [],
        run: [],
        show: [],
        beforeExit: [],
        libraryChanged: [],
    };
    const pending = new Map();
    const local = new Map(storageEntries);
    const utf8 = new TextEncoder();
    let nextId = 0;
    let generation = initialGeneration ?? 0;
    let library = initialLibrary ?? null;
    let started = false;
    let closing = false;

    function diagnostic(error) {
        send({ type: "diagnostic", message: String(error?.message ?? error).slice(0, 1000) });
    }

    function observe(name, callback) {
        if (typeof callback !== "function") throw new TypeError("Expected a callback");
        callbacks[name].push(callback);
        if (started && ["create", "run", "show"].includes(name)) {
            void invoke(callback, name === "create" ? plugin : undefined);
        }
    }

    async function invoke(callback, payload) {
        try {
            if (payload === undefined) await callback();
            else await callback(payload);
        } catch (error) {
            diagnostic(error);
        }
    }

    function emit(name, payload) {
        return Promise.all(callbacks[name].slice().map(callback => invoke(callback, payload)));
    }

    function request(method, args) {
        if (closing) return Promise.reject(new Error("The plugin window is closing"));
        if (!generation) return Promise.reject(new Error("The plugin window is starting"));
        if (pending.size >= 64) return Promise.reject(new Error("Too many plugin requests"));
        const id = ++nextId;
        return new Promise((resolve, reject) => {
            const timer = setTimeout(() => {
                pending.delete(id);
                reject(new Error("The Falcon request timed out"));
            }, 15000);
            pending.set(id, { resolve, reject, timer });
            try {
                send({ type: "call", id, generation, method, args });
            } catch (error) {
                clearTimeout(timer);
                pending.delete(id);
                reject(error);
            }
        });
    }

    function methods(namespace, names) {
        return Object.freeze(Object.fromEntries(names.map(name => [name, (...args) => request(
            namespace + "." + name, args,
        )])));
    }

    const item = methods("item", [
        "get", "getAll", "getById", "getByIds", "getSelected", "count", "countAll",
        "countSelected", "getIdsWithModifiedAt", "open", "select", "getThumbnail",
    ]);
    const folder = methods("folder", ["get", "getAll", "getById", "getByIds", "open"]);
    const smart = methods("smartFolder", ["get", "getAll", "getById", "getByIds", "getItems", "open"]);
    function smartFolder(value) {
        if (!value) return value;
        const id = value.id;
        return Object.assign(value, {
            getItems: (...args) => smart.getItems(id, ...args),
        });
    }

    const eagle = Object.freeze({
        ...(inline ? { falcon: Object.freeze({ inline: true }) } : {}),
        onPluginCreate: callback => observe("create", callback),
        onPluginRun: callback => observe("run", callback),
        onPluginShow: callback => observe("show", callback),
        onPluginBeforeExit: callback => observe("beforeExit", callback),
        onLibraryChanged: callback => observe("libraryChanged", callback),
        library: Object.freeze({
            get path() { return library?.path ?? ""; },
            get name() { return library?.name ?? ""; },
            info: () => request("library.info", []),
            openAll: (...args) => request("library.openAll", args),
        }),
        item,
        folder,
        smartFolder: Object.freeze({
            get: async (...args) => (await smart.get(...args)).map(smartFolder),
            getAll: async (...args) => (await smart.getAll(...args)).map(smartFolder),
            getById: async (...args) => smartFolder(await smart.getById(...args)),
            getByIds: async (...args) => (await smart.getByIds(...args)).map(smartFolder),
            open: smart.open,
        }),
    });
    Object.defineProperty(window, "eagle", { value: eagle });

    // Keep Storage synchronous even when the browser treats a custom scheme
    // as an opaque origin. Persist only this plugin's string keys and values.
    function updateStorage(values) {
        const snapshot = Object.fromEntries(values);
        if (utf8.encode(encode(snapshot)).length > storageLimit) {
            throw new DOMException("Plugin storage limit exceeded", "QuotaExceededError");
        }
        send({ type: "store", values: snapshot });
        local.clear();
        for (const [key, value] of values) local.set(key, value);
    }
    const storage = {
        get length() { return local.size; },
        key: index => Array.from(local.keys())[index >>> 0] ?? null,
        getItem: key => local.get(String(key)) ?? null,
        setItem(key, value) {
            const values = new Map(local);
            values.set(String(key), String(value));
            updateStorage(values);
        },
        removeItem(key) {
            const values = new Map(local);
            if (values.delete(String(key))) updateStorage(values);
        },
        clear() {
            if (local.size) updateStorage(new Map());
        },
    };
    Object.defineProperty(window, "localStorage", {
        value: new Proxy(storage, {
            get(target, key) {
                return Reflect.has(target, key) || typeof key !== "string"
                    ? Reflect.get(target, key) : local.get(key);
            },
            set(_target, key, value) {
                storage.setItem(key, value);
                return true;
            },
            deleteProperty(_target, key) {
                storage.removeItem(key);
                return true;
            },
        }),
    });

    function rejectPending(reason) {
        for (const { reject, timer } of pending.values()) {
            clearTimeout(timer);
            reject(new Error(reason));
        }
        pending.clear();
    }

    Object.defineProperty(window, "__falconReceive", {
        value(secret, message) {
            if (secret !== token) return;
            switch (message.type) {
                case "theme_changed":
                    if (inline) {
                        const theme = message.dark ? "dark" : "light";
                        document.documentElement.dataset.falconTheme = theme;
                        document.documentElement.style.colorScheme = theme;
                    }
                    break;
                case "library_changed": {
                    const changed = generation !== message.generation;
                    if (changed) rejectPending("The active library changed");
                    generation = message.generation;
                    library = message.library;
                    if (started && changed) void emit("libraryChanged", eagle.library.path);
                    break;
                }
                case "start":
                    if (started || closing) break;
                    started = true;
                    void emit("create", plugin);
                    void emit("run");
                    void emit("show");
                    break;
                case "show":
                    if (started && !closing) {
                        void emit("run");
                        void emit("show");
                    }
                    break;
                case "result":
                case "error": {
                    const request = pending.get(message.id);
                    if (!request) break;
                    clearTimeout(request.timer);
                    pending.delete(message.id);
                    if (message.type === "result") request.resolve(message.result);
                    else request.reject(new Error(message.message));
                    break;
                }
                case "close":
                    if (closing) break;
                    closing = true;
                    rejectPending("The plugin window is closing");
                    void emit("beforeExit").then(() => send({ type: "closed" }));
                    break;
            }
        },
    });

    window.addEventListener("error", event => {
        if (event.error || event.message) diagnostic(event.error ?? event.message);
        else if (event.target?.tagName === "SCRIPT") diagnostic("A plugin script could not load");
    }, true);
    window.addEventListener("unhandledrejection", event => diagnostic(event.reason));
    window.addEventListener("DOMContentLoaded", () => send({ type: "ready" }), { once: true });

    // These APIs do not have a CSP resource type. The plugin window has no
    // use for file pickers, local network discovery or external sharing.
    for (const name of [
        "RTCPeerConnection", "webkitRTCPeerConnection", "RTCIceGatherer",
        "WebTransport", "showOpenFilePicker", "showSaveFilePicker", "showDirectoryPicker",
    ]) {
        Object.defineProperty(window, name, { value: undefined });
    }
    const showPicker = HTMLInputElement.prototype.showPicker;
    if (showPicker) {
        Object.defineProperty(HTMLInputElement.prototype, "showPicker", {
            value() {
                if (this.type !== "file") return showPicker.call(this);
                throw new DOMException("File selection is disabled", "SecurityError");
            },
        });
    }
    window.addEventListener("click", event => {
        if (event.composedPath().some(element =>
            element instanceof HTMLInputElement && element.type === "file"
            || element instanceof HTMLLabelElement && element.control?.type === "file"
        )) event.preventDefault();
    }, true);
})(...FALCON_PLUGIN_WINDOW_CONFIG);
