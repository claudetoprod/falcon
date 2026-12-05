"use strict";

const $ = id => document.getElementById(id);
const host = window.eagle;
const number = new Intl.NumberFormat();
const pageSize = 60;
const coverPageSize = 30;
const metadataFields = ["id", "name", "ext", "folders", "tags", "importedAt", "isDeleted", "noPreview"];
const settings = $("settings");
const coverPicker = $("cover-picker");
const viewAll = $("recent-view-all");
const togglePins = $("quick-toggle");
const sessionPreferences = new Map();
const thumbnailCache = new Map();
const pendingImages = new WeakMap();
const imageQueue = [];
const instance = {
  path: "",
  revision: 0,
  prefs: DashboardModel.preferences(),
  data: null,
  quickOpen: false,
  pinCapacity: 2,
  browser: null,
  coverLimit: coverPageSize
};
let refreshTimer;
let activeImages = 0;

function node(tag, className, text) {
  const element = document.createElement(tag);
  if (className) element.className = className;
  if (text !== undefined) element.textContent = text;
  return element;
}

function button(className, label, callback) {
  const element = node("button", className, label);
  element.type = "button";
  element.addEventListener("click", callback);
  return element;
}

function countOf(count, unit = "item") {
  return `${number.format(count)} ${unit}${count === 1 ? "" : "s"}`;
}

function empty(message) {
  return node("p", "empty", message);
}

function notice(message = "") {
  $("notice").textContent = message;
  $("notice").hidden = !message;
}

function preferenceKey(path) {
  return `dashboard.preferences.v1:${path}`;
}

function readPreferences(path) {
  if (sessionPreferences.has(path)) return sessionPreferences.get(path);
  try {
    return DashboardModel.preferences(JSON.parse(window.localStorage.getItem(preferenceKey(path))));
  } catch {
    return DashboardModel.preferences();
  }
}

function savePreferences() {
  if (!instance.path) return;
  sessionPreferences.set(instance.path, instance.prefs);
  try {
    window.localStorage.setItem(preferenceKey(instance.path), JSON.stringify(instance.prefs));
  } catch {
    notice("Dashboard settings apply to this session.");
  }
}

function resizeQuick() {
  const width = $("pins").clientWidth;
  if (!width) return;
  const capacity = Math.max(1, Math.floor((width + 10) / 250)) * 2;
  if (instance.pinCapacity !== capacity) {
    instance.pinCapacity = capacity;
    renderQuick();
  }
}

const imageObserver = new IntersectionObserver(entries => {
  for (const entry of entries) {
    if (!entry.isIntersecting) continue;
    const image = entry.target;
    imageObserver.unobserve(image);
    const job = pendingImages.get(image);
    pendingImages.delete(image);
    if (job) imageQueue.push(job);
  }
  fillImages();
}, { rootMargin: "160px" });

function fillImages() {
  while (activeImages < 6 && imageQueue.length) {
    const { image, item, revision } = imageQueue.shift();
    if (!image.isConnected || revision !== instance.revision) continue;
    activeImages++;
    loadImage(image, item, revision).finally(() => {
      activeImages--;
      fillImages();
    });
  }
}

async function loadImage(image, item, revision) {
  let url;
  try {
    if (typeof host.item.getThumbnail === "function") {
      if (!thumbnailCache.has(item.id)) {
        if (thumbnailCache.size >= 128) thumbnailCache.delete(thumbnailCache.keys().next().value);
        thumbnailCache.set(item.id, Promise.resolve(host.item.getThumbnail(item.id)).catch(() => null));
      }
      url = await thumbnailCache.get(item.id);
    } else {
      url = item.thumbnailURL;
    }
  } catch {
    return;
  }
  if (revision !== instance.revision || !image.isConnected || typeof url !== "string") return;
  if (/^(file:\/\/|data:image\/(png|jpeg|webp|gif);base64,)/i.test(url)) image.src = url;
}

function thumbnail(item, className, placeholder) {
  const frame = node("span", className);
  frame.append(node("span", "placeholder", placeholder));
  if (!item) return frame;

  const image = node("img");
  image.alt = "";
  image.decoding = "async";
  image.addEventListener("load", () => frame.classList.add("has-image"), { once: true });
  frame.append(image);
  pendingImages.set(image, { image, item, revision: instance.revision });
  imageObserver.observe(image);
  return frame;
}

function clearThumbnails() {
  imageObserver.disconnect();
  imageQueue.length = 0;
  thumbnailCache.clear();
}

function assetCard(item, onOpen = () => openTarget("item", item.id)) {
  const card = button("asset", undefined, onOpen);
  const ext = item.ext?.toUpperCase() || "FILE";
  card.title = item.name || "Untitled Item";
  card.setAttribute("aria-label", card.title);
  const frame = thumbnail(item, "asset-image", ext);
  if (item.ext) frame.append(node("span", "extension", ext));
  card.append(frame);
  if (instance.prefs.showFilenames || coverPicker.open) {
    card.append(node("span", "file-name", card.title));
  }
  return card;
}

function folderArtwork(folder, style) {
  const items = DashboardModel.coverItems(folder, instance.data.itemById, style, instance.prefs.covers[folder.id]);

  const artwork = node("span", `artwork artwork-${items.length}`);
  artwork.setAttribute("aria-hidden", "true");
  if (!items.length) {
    const icon = node("span", folder.locked ? "lock-icon" : "folder-icon");
    if (["red", "orange", "yellow", "green", "aqua", "blue", "purple", "pink"].includes(folder.color)) {
      icon.dataset.color = folder.color;
    }
    artwork.append(icon);
  }
  for (const item of items) artwork.append(thumbnail(item, "artwork-cell", item.ext?.toUpperCase() || ""));
  return artwork;
}

function folderCard(folder, variant) {
  const card = button(`collection ${variant}`, undefined, () => {
    if (folder.kind === "smartFolder") openSmartFolder(folder, card);
    else openTarget("folder", folder.id);
  });
  card.title = folder.name;
  card.append(folderArtwork(folder, variant === "folder-card" ? instance.prefs.coverStyle : "single"));

  const details = node("span", "card-details");
  if (variant === "featured-card") details.append(node("span", "featured-label", "Featured Collection"));
  details.append(node("span", "collection-name", folder.name));

  if (folder.locked) {
    details.append(node("span", "collection-meta", "Locked"));
  } else if (instance.prefs.showCounts && !folder.matchesUnavailable) {
    const count = countOf(folder.items.length);
    const subfolders = folder.children.filter(child => !child.locked).length;
    const label = variant === "folder-card" && subfolders ? `${count} · ${countOf(subfolders, "subfolder")}` : count;
    details.append(node("span", "collection-meta", label));
  }

  if (variant === "featured-card") {
    details.append(node("span", "open-label", "Open →"));
  } else if (variant === "pin-card") {
    const arrow = node("span", "pin-arrow", "›");
    arrow.setAttribute("aria-hidden", "true");
    card.append(arrow);
  }
  card.append(details);
  return card;
}

function renderRecent() {
  const items = instance.data.items.slice(0, instance.prefs.recentLimit);
  $("recent").hidden = !instance.prefs.showRecent;
  if (!instance.prefs.showRecent) {
    $("recent-items").replaceChildren();
    return;
  }
  $("recent-count").textContent = items.length ? number.format(items.length) : "";
  viewAll.hidden = instance.data.items.length <= items.length;
  $("recent-items").replaceChildren(...items.map(item => assetCard(item)));
  if (!items.length) $("recent-items").append(empty("No recently imported items."));
}

function renderQuick() {
  if (!instance.data) return;
  const { first, rest } = DashboardModel.featuredPins(instance.data.pins, instance.prefs.featured);
  $("quick").hidden = !instance.prefs.showQuick;
  if (!instance.prefs.showQuick) {
    $("featured").replaceChildren();
    $("pins").replaceChildren();
    return;
  }
  $("quick-count").textContent = first ? number.format(rest.length + 1) : "";
  if (!first) {
    $("quick-cards").classList.add("quick-empty");
    $("featured").replaceChildren(empty("Pin folders in the library to add them here."));
    $("pins").replaceChildren();
    togglePins.hidden = true;
    return;
  }
  $("quick-cards").classList.remove("quick-empty");
  $("quick-cards").classList.toggle("quick-single", !rest.length);
  const overflow = rest.length > instance.pinCapacity;
  const expanded = instance.quickOpen && overflow;
  togglePins.hidden = !overflow;
  togglePins.textContent = expanded ? "View Less" : "View All";
  togglePins.setAttribute("aria-expanded", String(expanded));
  $("featured").replaceChildren(folderCard(first, "featured-card"));
  $("pins").replaceChildren(...(expanded ? rest : rest.slice(0, instance.pinCapacity))
    .map(folder => folderCard(folder, "pin-card")));
}

function renderFolders() {
  $("folders").hidden = !instance.prefs.showFolders;
  if (!instance.prefs.showFolders) {
    $("folder-cards").replaceChildren();
    return;
  }
  const folders = instance.data.roots;
  $("folders-count").textContent = folders.length ? number.format(folders.length) : "";
  $("folder-cards").replaceChildren(...folders.map(folder => folderCard(folder, "folder-card")));
  if (!folders.length) $("folder-cards").append(empty("No folders in this library."));
}

function renderOverview() {
  $("overview").hidden = !instance.prefs.showOverview;
  if (!instance.prefs.showOverview) return;
  const { assets, folders, tags, storageMode } = instance.data.stats;
  const stats = [["Assets", number.format(assets)], ["Folders", number.format(folders)], ["Tags", number.format(tags)]];
  if (storageMode) stats.push(["Storage Mode", storageMode]);
  $("statistics").replaceChildren(...stats.map(([label, value]) => {
    const stat = node("div", "stat");
    stat.append(node("dt", "", label), node("dd", "", value));
    return stat;
  }));
}

function renderDashboard() {
  const { data, prefs } = instance;
  document.documentElement.dataset.recentSize = prefs.recentSize;
  document.documentElement.dataset.folderSize = prefs.folderSize;
  if (data) {
    renderRecent();
    renderQuick();
    renderFolders();
    renderOverview();
  }
  $("dashboard").hidden = !data || Boolean(instance.browser);
  $("settings-button").disabled = !data;
  if (data && !Object.entries(prefs).some(([key, value]) =>
    ["showRecent", "showQuick", "showFolders", "showOverview"].includes(key) && value)) {
    notice("All Dashboard sections are hidden.");
  }
  renderBrowser();
}

async function openTarget(type, id) {
  const revision = instance.revision;
  notice();
  try {
    let preview = type === "item";
    let opened = preview ? await host.item.open(id, { window: true }) : await host.folder.open(id);
    if (revision !== instance.revision) return;
    if (preview && opened === false) {
      preview = false;
      opened = await host.item.open(id);
    }
    if (opened === false) throw new Error("Target unavailable.");
    if (!preview && revision === instance.revision) await host.app?.show?.();
  } catch {
    if (revision !== instance.revision) return;
    notice(type === "item" ? "This item is unavailable." : "This folder is unavailable.");
  }
}

function openBrowser(browser) {
  instance.browser = { ...browser, limit: pageSize };
  $("dashboard").hidden = true;
  renderBrowser();
  $("browser-heading").focus();
  window.scrollTo(0, 0);
}

function openSmartFolder(folder, focus) {
  openBrowser({
    folderId: folder.id,
    title: folder.name,
    focus,
    items: folder.items,
    emptyMessage: folder.matchesUnavailable
      ? "This version of Eagle cannot show smart folder results here."
      : "No items match this smart folder."
  });
}

function renderBrowser() {
  const browser = instance.browser;
  $("item-browser").hidden = !browser;
  if (!browser) {
    $("browser-items").replaceChildren();
    return;
  }
  $("browser-heading").textContent = browser.title;
  $("browser-count").textContent = number.format(browser.items.length);
  $("browser-items").replaceChildren(...browser.items.slice(0, browser.limit).map(item => assetCard(item)));
  if (!browser.items.length) $("browser-items").append(empty(browser.emptyMessage));
  $("more-items").hidden = browser.items.length <= browser.limit;
}

function renderSettings() {
  for (const input of settings.querySelectorAll("[name]")) {
    const value = instance.prefs[input.name];
    if (input.type === "checkbox") input.checked = value;
    else input.value = String(value);
  }
  const featured = $("featured-choice");
  featured.replaceChildren(new Option("Automatic", ""), ...instance.data.pins
    .map(folder => new Option(folder.name, folder.id)));
  featured.value = [...featured.options].some(option => option.value === instance.prefs.featured)
    ? instance.prefs.featured : "";
  featured.disabled = !instance.data.pins.length;

  const coverFolder = $("cover-folder");
  const selected = coverFolder.value;
  const options = [...instance.data.folders.values()].filter(folder => !folder.locked)
    .map(folder => new Option(folder.name, folder.id));
  coverFolder.replaceChildren(...options);
  if (options.some(option => option.value === selected)) coverFolder.value = selected;
  coverFolder.disabled = !options.length;
  updateCoverActions();
}

function updateCoverActions() {
  const id = $("cover-folder").value;
  $("choose-cover").disabled = !id || !instance.data?.items.length;
  $("clear-cover").disabled = !id || !instance.prefs.covers[id];
}

function changePreferences() {
  notice();
  savePreferences();
  renderDashboard();
}

function renderCoverPicker() {
  const folder = instance.data.folders.get($("cover-folder").value);
  const query = $("cover-search").value.trim().toLocaleLowerCase();
  const images = instance.data.items.filter(item =>
    DashboardModel.canCover(item) && String(item.name).toLocaleLowerCase().includes(query)
    && (typeof host.item.getThumbnail === "function" || item.thumbnailURL));
  if (!query && folder) {
    const local = new Set(folder.items);
    images.sort((a, b) => Number(local.has(b)) - Number(local.has(a)));
  }
  $("cover-items").replaceChildren(...images.slice(0, instance.coverLimit).map(item => assetCard(item, () => {
    if (!folder || !instance.data.itemById.has(item.id)) return;
    instance.prefs.covers[folder.id] = item.id;
    coverPicker.close();
    changePreferences();
    updateCoverActions();
  })));
  if (!images.length) $("cover-items").append(empty("No matching images."));
  $("more-covers").hidden = images.length <= instance.coverLimit;
}

function useLibrary(path) {
  if (path === instance.path) return;
  instance.path = path;
  instance.data = null;
  instance.browser = null;
  instance.prefs = readPreferences(path);
  instance.quickOpen = false;
  if (coverPicker.open) coverPicker.close();
  if (settings.open) settings.close();
  $("library-name").textContent = "";
  $("item-browser").hidden = true;
  $("browser-items").replaceChildren();
  $("cover-items").replaceChildren();
  for (const id of ["recent-items", "featured", "pins", "folder-cards", "statistics"]) {
    $(id).replaceChildren();
  }
  renderDashboard();
  window.scrollTo(0, 0);
}

async function getPages(get, fields, revision) {
  const limit = 1024;
  const items = [];
  while (revision === instance.revision) {
    const page = await get({ fields, offset: items.length, limit });
    if (page.length > limit) throw new Error("Item query did not honor its page size.");
    items.push(...page);
    if (page.length < limit) break;
  }
  return items;
}

function getLibraryItems(revision) {
  if (typeof host.item.getThumbnail === "function" && typeof host.item.get === "function") {
    return getPages(options => host.item.get(options), metadataFields, revision);
  }
  return host.item.getAll();
}

async function getSmartMatches(folder, data, revision) {
  try {
    const smart = await host.smartFolder?.getById?.(folder.id);
    if (!smart?.getItems) throw new Error("Smart folder queries unavailable.");
    const fields = ["id"];
    const matches = typeof host.item.getThumbnail === "function"
      ? await getPages(options => smart.getItems(options), fields, revision)
      : await smart.getItems({ fields });
    folder.items = DashboardModel.smartItems(matches, data.itemById);
  } catch {
    folder.matchesUnavailable = true;
  }
}

async function refresh() {
  if (!host) return notice("Open this plugin from Eagle or Falcon.");
  const revision = ++instance.revision;
  clearThumbnails();
  const path = host.library.path || "";
  useLibrary(path);
  if (!path) {
    notice("Open a library to use Dashboard.");
    return;
  }
  if (!instance.data) notice("Loading library…");

  try {
    const [info, items] = await Promise.all([host.library.info(), getLibraryItems(revision)]);
    if (revision !== instance.revision || host.library.path !== path) return;
    if (!info || (info.path && info.path !== path)) throw new Error("Library unavailable.");
    const data = DashboardModel.snapshot(info, items);
    const smartPins = data.pins.filter(folder => folder.kind === "smartFolder");
    const smartBatchSize = 4;
    for (let start = 0; start < smartPins.length && revision === instance.revision; start += smartBatchSize) {
      await Promise.all(smartPins.slice(start, start + smartBatchSize)
        .map(folder => getSmartMatches(folder, data, revision)));
    }
    if (revision !== instance.revision || host.library.path !== path) return;

    instance.data = data;
    $("library-name").textContent = info.name || host.library.name || "";
    if (instance.browser?.kind === "recent") {
      instance.browser.items = data.items;
    } else if (instance.browser) {
      const folder = data.pins.find(pin => pin.id === instance.browser.folderId && pin.kind === "smartFolder");
      if (folder) {
        instance.browser.items = folder.items;
        instance.browser.title = folder.name;
      } else {
        instance.browser = null;
      }
    }
    notice();
    renderDashboard();
    if (settings.open) renderSettings();
    if (coverPicker.open) renderCoverPicker();
  } catch {
    if (revision !== instance.revision) return;
    instance.data = null;
    instance.browser = null;
    notice("Could not read this library. Reopen Dashboard to try again.");
    renderDashboard();
  }
}

function scheduleRefresh() {
  clearTimeout(refreshTimer);
  refreshTimer = setTimeout(refresh, 35);
}

$("settings-button").addEventListener("click", () => {
  renderSettings();
  settings.showModal();
});
settings.addEventListener("change", event => {
  const field = event.target;
  if (!Object.hasOwn(instance.prefs, field.name) || !field.name) return;
  instance.prefs[field.name] = field.type === "checkbox" ? field.checked
    : field.name === "recentLimit" ? Number(field.value) : field.value;
  changePreferences();
});
$("cover-folder").addEventListener("change", updateCoverActions);
$("choose-cover").addEventListener("click", () => {
  $("cover-search").value = "";
  instance.coverLimit = coverPageSize;
  coverPicker.showModal();
  renderCoverPicker();
});
$("clear-cover").addEventListener("click", () => {
  delete instance.prefs.covers[$("cover-folder").value];
  changePreferences();
  updateCoverActions();
});
$("cover-search").addEventListener("input", () => {
  instance.coverLimit = coverPageSize;
  renderCoverPicker();
});
$("more-covers").addEventListener("click", () => {
  instance.coverLimit += coverPageSize;
  renderCoverPicker();
});
coverPicker.addEventListener("close", () => $("cover-items").replaceChildren());
viewAll.addEventListener("click", () => openBrowser({
  title: "Recently Imported",
  kind: "recent",
  focus: viewAll,
  items: instance.data.items,
  emptyMessage: "No recently imported items."
}));
togglePins.addEventListener("click", () => {
  instance.quickOpen = !instance.quickOpen;
  renderQuick();
});
$("back").addEventListener("click", () => {
  const { focus } = instance.browser;
  instance.browser = null;
  $("dashboard").hidden = false;
  renderBrowser();
  focus?.focus();
});
$("more-items").addEventListener("click", () => {
  instance.browser.limit += pageSize;
  renderBrowser();
});
new ResizeObserver(() => requestAnimationFrame(resizeQuick)).observe($("pins"));
host?.onPluginCreate?.(scheduleRefresh);
host?.onPluginRun?.(scheduleRefresh);
host?.onPluginShow?.(scheduleRefresh);
host?.onLibraryChanged?.(path => {
  instance.revision++;
  clearThumbnails();
  useLibrary(path || "");
  scheduleRefresh();
});
scheduleRefresh();
