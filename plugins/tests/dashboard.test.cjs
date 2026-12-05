"use strict";

const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const test = require("node:test");
const { runInThisContext } = require("node:vm");
const model = readFileSync(require.resolve("../dashboard/model.js"), "utf8");
const { coverItems, featuredPins, preferences, smartItems, snapshot } =
  runInThisContext(model + "\nDashboardModel;");

test("recent items use import time and exclude trash or protected descendants", () => {
  const library = {
    folders: [
      { id: "public", name: "Public", children: [{ id: "public-child" }] },
      { id: "private", password: "encoded", children: [{ id: "private-child" }] }
    ]
  };
  const data = snapshot(library, [
    { id: "revised", importedAt: 1, modifiedAt: 60, folders: ["public"] },
    { id: "recent", importedAt: 3, modifiedAt: 4, folders: ["public", "public-child"] },
    { id: "old-format", modificationTime: 2 },
    { id: "private", importedAt: 50, folders: ["public", "private-child"], tags: ["hidden"] },
    { id: "trash", importedAt: 55, isDeleted: true, tags: ["hidden"] }
  ]);

  assert.deepEqual(data.items.map(item => item.id), ["recent", "old-format", "revised"]);
  assert.deepEqual(data.folders.get("public").items.map(item => item.id), ["recent", "revised"]);
  assert.equal(data.folders.get("private-child").items.length, 0);
  assert.equal(data.stats.folders, 2);
  assert.equal(data.stats.tags, 0);

  const smart = smartItems([{ id: "revised" }, { id: "private" }, { id: "recent" }, { id: "recent" }], data.itemById);
  assert.deepEqual(smart.map(item => item.id), ["recent", "revised"]);
});

test("quick access retains valid pins and falls back when a featured folder disappears", () => {
  const data = snapshot({
    folders: [{ id: "one" }, { id: "protected", isLocked: true }],
    smartFolders: [{ id: "two" }],
    quickAccess: [
      "one", { type: "folder", id: "one" }, "deleted", "protected",
      { type: "smartFolder", id: "two" }, { type: "unknown", id: "one" }
    ]
  }, []);

  assert.deepEqual(data.pins.map(folder => folder.id), ["one", "two"]);
  assert.equal(featuredPins(data.pins, "two").first.id, "two");
  assert.equal(featuredPins(data.pins, "deleted").first.id, "one");
  assert.equal(featuredPins([], "two").first, undefined);
});

test("stored preferences retain known values and reject malformed values", () => {
  const prefs = preferences(JSON.parse('{"recentLimit":1000,"recentSize":"large","showRecent":false,"folderSize":3,"covers":{"root":"cover","__proto__":"special","invalid":false}}'));

  assert.equal(prefs.recentLimit, 20);
  assert.equal(prefs.recentSize, "large");
  assert.equal(prefs.folderSize, "medium");
  assert.equal(prefs.showRecent, false);
  assert.equal(prefs.covers.root, "cover");
  assert.equal(prefs.covers.__proto__, "special");
  assert.equal(prefs.covers.invalid, undefined);
  assert.equal(Object.getPrototypeOf(prefs.covers), null);
});

test("folder mosaics use the explicit cover and direct items before visible descendants", () => {
  const data = snapshot({
    folders: [{
      id: "root",
      coverId: "explicit",
      children: [{ id: "child" }, { id: "locked", password: "encoded" }]
    }]
  }, [
    { id: "direct", folders: ["root", "child"] },
    { id: "child", importedAt: 10, folders: ["child"] },
    { id: "explicit" },
    { id: "private", folders: ["locked"] },
    { id: "invalid", noPreview: true }
  ]);

  const root = data.folders.get("root");
  const ids = covers => covers.map(item => item.id);
  assert.deepEqual(ids(coverItems(root, data.itemById, "mosaic", "private")), ["explicit", "direct", "child"]);
  assert.deepEqual(ids(coverItems(root, data.itemById, "single", "invalid")), ["explicit"]);
  assert.deepEqual(ids(coverItems(root, data.itemById, "classic", "child")), ["child"]);
  assert.deepEqual(ids(coverItems(root, data.itemById, "classic")), []);
});
