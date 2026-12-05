const DashboardModel = (() => {
  "use strict";

  const sizes = ["small", "medium", "large"];
  const styleOptions = ["mosaic", "single", "classic"];
  const limits = [5, 10, 15, 20, 30, 50];

  const defaults = {
    showRecent: true,
    showQuick: true,
    showFolders: true,
    showOverview: false,
    showFilenames: true,
    showCounts: true,
    recentLimit: 20,
    recentSize: "medium",
    folderSize: "medium",
    coverStyle: "mosaic",
    featured: ""
  };

  function preferences(input) {
    const saved = input ?? {};
    const prefs = { ...defaults, covers: Object.create(null) };
    for (const [key, value] of Object.entries(defaults)) {
      if (typeof value === "boolean" && typeof saved[key] === "boolean") {
        prefs[key] = saved[key];
      }
    }
    if (limits.includes(saved.recentLimit)) prefs.recentLimit = saved.recentLimit;
    if (sizes.includes(saved.recentSize)) prefs.recentSize = saved.recentSize;
    if (sizes.includes(saved.folderSize)) prefs.folderSize = saved.folderSize;
    if (styleOptions.includes(saved.coverStyle)) prefs.coverStyle = saved.coverStyle;
    if (typeof saved.featured === "string") prefs.featured = saved.featured;
    if (saved.covers && typeof saved.covers === "object") {
      for (const [id, asset] of Object.entries(saved.covers)) {
        if (typeof asset === "string") prefs.covers[id] = asset;
      }
    }
    return prefs;
  }

  function list(values) {
    return Array.isArray(values) ? values : [];
  }

  function flattenFolders(values, kind) {
    const folders = new Map();
    function visit(nodes, parent) {
      for (const node of list(nodes)) {
        if (!node || typeof node.id !== "string" || folders.has(node.id)) continue;
        const folder = {
          id: node.id,
          name: node.name || "Untitled Folder",
          coverId: node.coverId,
          color: node.iconColor,
          kind,
          locked: Boolean(parent?.locked || node.password || node.isLocked || node.locked),
          parent: parent?.id,
          children: [],
          directItems: [],
          items: []
        };
        folders.set(node.id, folder);
        parent?.children.push(folder);
        visit(node.children, folder);
      }
    }
    visit(values, null);
    return folders;
  }

  function byImport(a, b) {
    const date = item => Number(item.importedAt || item.modificationTime || item.modifiedAt) || 0;
    return date(b) - date(a) || b.id.localeCompare(a.id);
  }

  function snapshot(info, assets) {
    const folders = flattenFolders(info.folders, "folder");
    const smartFolders = flattenFolders(info.smartFolders, "smartFolder");
    const roots = [...folders.values()].filter(folder => !folder.parent);
    const itemById = new Map();
    for (const item of list(assets)) {
      if (item && typeof item.id === "string" && !item.isDeleted && !item.isLocked
        && !list(item.folders).some(id => folders.get(id)?.locked)) {
        itemById.set(item.id, item);
      }
    }
    const items = [...itemById.values()].sort(byImport);

    for (const item of items) {
      const ancestors = new Set();
      for (const id of new Set(list(item.folders))) {
        let folder = folders.get(id);
        folder?.directItems.push(item);
        while (folder && !ancestors.has(folder)) {
          ancestors.add(folder);
          folder.items.push(item);
          folder = folders.get(folder.parent);
        }
      }
    }

    const pins = [];
    const seen = new Set();
    for (const entry of list(info.quickAccess)) {
      const kind = typeof entry === "string" ? "folder" : entry?.type;
      const id = typeof entry === "string" ? entry : entry?.id;
      const folder = kind === "smartFolder" ? smartFolders.get(id)
        : kind === "folder" ? folders.get(id) : null;
      if (folder && !seen.has(folder) && !folder.locked) {
        pins.push(folder);
        seen.add(folder);
      }
    }

    const tags = new Set(items.flatMap(item => list(item.tags)));
    return {
      items,
      itemById,
      folders,
      roots,
      pins,
      stats: {
        assets: items.length,
        folders: [...folders.values()].filter(folder => !folder.locked).length,
        tags: tags.size,
        storageMode: typeof info.storageMode === "string" ? info.storageMode : ""
      }
    };
  }

  function featuredPins(pins, featured) {
    const first = pins.find(folder => folder.id === featured) ?? pins[0];
    return { first, rest: pins.filter(folder => folder !== first) };
  }

  function smartItems(matches, itemById) {
    return [...new Set(list(matches).map(match => itemById.get(match?.id)).filter(Boolean))].sort(byImport);
  }

  function canCover(item) {
    return item && !item.noPreview && item.ext?.toLowerCase() !== "txt";
  }

  function coverItems(folder, itemById, style, customId) {
    if (folder.locked) return [];
    const custom = itemById.get(customId);
    if (canCover(custom)) return [custom];
    if (style === "classic") return [];

    const limit = style === "mosaic" ? 4 : 1;
    const covers = new Set();
    const candidates = [folder];
    for (const candidate of candidates) {
      if (candidate.locked) continue;
      const explicit = itemById.get(candidate.coverId);
      if (canCover(explicit)) covers.add(explicit);
      const own = candidate.kind === "smartFolder" ? candidate.items : candidate.directItems;
      for (const item of own) {
        if (covers.size === limit) break;
        if (canCover(item)) covers.add(item);
      }
      if (covers.size === limit) break;
      candidates.push(...candidate.children);
    }
    return [...covers];
  }

  return { preferences, snapshot, featuredPins, smartItems, canCover, coverItems };
})();
