(function (entry, token, storageEntries, storageLimit, manifest, initialGeneration, initialLibrary, inline, initialHandoff) {
    "use strict";

    const page = new URL(location.href);
    page.hash = "";
    if (window.top !== window || page.href !== entry) return;
    const plugin = Object.freeze({ manifest, path: new URL("/", entry).href });

    const post = window.ipc.postMessage.bind(window.ipc);
    const encode = JSON.stringify;
    const send = message => post(encode({ __proto__: null, ...message, token }));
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

    function request(method, args, timeout = 15000) {
        if (closing) return Promise.reject(new Error("The plugin window is closing"));
        if (!generation) return Promise.reject(new Error("The plugin window is starting"));
        if (pending.size >= 64) return Promise.reject(new Error("Too many plugin requests"));
        const id = ++nextId;
        return new Promise((resolve, reject) => {
            const timer = timeout && setTimeout(() => {
                pending.delete(id);
                reject(new Error("The Falcon request timed out"));
            }, timeout);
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

    function homeGestures() {
        const getter = (prototype, name) => Function.call.bind(
            Object.getOwnPropertyDescriptor(prototype, name).get,
        );
        const phase = getter(Event.prototype, "eventPhase");
        const button = getter(MouseEvent.prototype, "button");
        const buttons = getter(MouseEvent.prototype, "buttons");
        const clientX = getter(MouseEvent.prototype, "clientX");
        const clientY = getter(MouseEvent.prototype, "clientY");
        const defer = window.setTimeout.bind(window);
        let observed;
        let pressedPointer;
        let activeDrag;

        function observeGesture(event, type, pointer) {
            observed = {
                event, type, pointer,
                x: clientX(event) * window.devicePixelRatio,
                y: clientY(event) * window.devicePixelRatio,
            };
        }

        // One observed native event authorizes one call during its dispatch.
        function consume(event, first, second) {
            if (!observed || observed.event !== event || !event.isTrusted || phase(event) === 0
                || (observed.type !== first && observed.type !== second)) {
                throw new TypeError("Expected a current Home input event");
            }
            const gesture = observed;
            observed = undefined;
            return gesture;
        }

        window.addEventListener("contextmenu", event => {
            if (event.isTrusted) observeGesture(event, "contextmenu");
        }, true);
        window.addEventListener("dblclick", event => {
            if (event.isTrusted && button(event) === 0) observeGesture(event, "double");
        }, true);
        const middleEvent = "onauxclick" in window ? "auxclick" : "mouseup";
        window.addEventListener(middleEvent, event => {
            if (event.isTrusted && button(event) === 1) observeGesture(event, "middle");
        }, true);

        function dragSignal(method, args) {
            if (!closing && generation) send({ type: "call", id: ++nextId, generation, method, args });
        }

        function dragCancel() {
            if (!activeDrag) return;
            activeDrag = undefined;
            dragSignal("falcon.dragCancel", []);
        }

        if (window.PointerEvent) {
            const pointerId = getter(PointerEvent.prototype, "pointerId");
            const isPrimary = getter(PointerEvent.prototype, "isPrimary");
            window.addEventListener("pointerdown", event => {
                if (!event.isTrusted || !isPrimary(event) || button(event) !== 0) return;
                dragCancel();
                pressedPointer = pointerId(event);
            }, true);
            window.addEventListener("pointermove", event => {
                if (!event.isTrusted || pointerId(event) !== pressedPointer) return;
                if (buttons(event) & 1) {
                    observeGesture(event, "pointermove", pressedPointer);
                } else {
                    pressedPointer = undefined;
                    dragCancel();
                }
            }, true);
            for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
                window.addEventListener(type, event => {
                    if (!event.isTrusted || pointerId(event) !== pressedPointer) return;
                    if (type === "pointerup" && button(event) !== 0) return;
                    observeGesture(event, type, pressedPointer);
                    pressedPointer = undefined;
                    const drag = activeDrag;
                    // Cancel if the card never receives the end event or no longer exists.
                    defer(() => {
                        if (activeDrag === drag) dragCancel();
                    }, 0);
                }, true);
            }
        }

        return Object.freeze({
            inline: true,
            openItemMenu(id, event) {
                const { x, y } = consume(event, "contextmenu");
                return request("falcon.itemMenu", [id, x, y]);
            },
            activateItem(id, event) {
                const { type } = consume(event, "double", "middle");
                return request("falcon.activateItem", [id, type]);
            },
            dragStart(ids, event) {
                const { pointer, x, y } = consume(event, "pointermove");
                if (activeDrag || pointer !== pressedPointer) {
                    throw new TypeError("Expected the start of a Home drag");
                }
                activeDrag = { pointer };
                return request("falcon.dragStart", [ids, x, y]);
            },
            dragMove(event) {
                const { pointer, x, y } = consume(event, "pointermove");
                if (activeDrag?.pointer !== pointer) throw new TypeError("No Home drag is active");
                dragSignal("falcon.dragMove", [x, y]);
            },
            dragEnd(event) {
                const { pointer, x, y } = consume(event, "pointerup");
                if (activeDrag?.pointer !== pointer) throw new TypeError("No Home drag is active");
                activeDrag = undefined;
                dragSignal("falcon.dragEnd", [x, y]);
            },
            dragCancel,
        });
    }

    function imageHandoff(initial) {
        let clicked;
        const phase = Function.call.bind(Object.getOwnPropertyDescriptor(Event.prototype, "eventPhase").get);
        const button = Function.call.bind(Object.getOwnPropertyDescriptor(MouseEvent.prototype, "button").get);
        window.addEventListener("click", event => {
            if (event.isTrusted && button(event) === 0) clicked = event;
        }, true);
        return Object.freeze({
            item: initial.item && Object.freeze(initial.item),
            preview: () => request("falcon.imageHandoff.preview", []),
            open(destination, event) {
                if (!event || clicked !== event || !event.isTrusted || phase(event) === 0) {
                    throw new TypeError("Choose an image destination with a click");
                }
                clicked = undefined;
                return request("falcon.imageHandoff.open", [destination], 0);
            },
        });
    }

    const eagle = Object.freeze({
        ...(inline ? { falcon: homeGestures() } : {}),
        ...(!inline && initialHandoff ? {
            falcon: Object.freeze({ imageHandoff: imageHandoff(initialHandoff) }),
        } : {}),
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
