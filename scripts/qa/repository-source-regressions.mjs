import assert from "node:assert/strict";
import fs from "node:fs";
import { test } from "node:test";
import vm from "node:vm";
import ts from "typescript";
import { parseCommunityFeed } from "../../src/utils/community.ts";

const bundled = JSON.parse(
  fs.readFileSync(new URL("../../public/community.json", import.meta.url))
);
const source = ts.transpileModule(
  fs.readFileSync(
    new URL("../../src/services/community.ts", import.meta.url),
    "utf8"
  ),
  {
    compilerOptions: {
      module: ts.ModuleKind.CommonJS,
      target: ts.ScriptTarget.ES2022,
    },
  }
).outputText;

const legacyCache = "saumcl.community.feed";
const publishedCache = "saumcl.community.published";
const published = { schemaVersion: 1, rewards: [], links: [] };
const repositories = [
  "https://gitlab.com/api/v4/projects/90838392/repository/files/public%2Fcommunity.json/raw?ref=main",
  "https://raw.githubusercontent.com/Supaio/SAUMCL/main/public/community.json",
  "https://gitlab.com/Supaio/saumcl/-/raw/main/public/community.json",
];

const setup = (responses, cached = {}, preview = null) => {
  const requested = [];
  const storage = new Map(
    Object.entries(cached).map(([key, value]) => [key, JSON.stringify(value)])
  );
  const context = {
    exports: {},
    require(name) {
      if (name === "@tauri-apps/api/core")
        return { invoke: async () => preview };
      if (name === "@tauri-apps/plugin-http")
        return {
          fetch: async (url) => {
            requested.push(url);
            const body = responses.shift();
            return { ok: body != null, json: async () => body };
          },
        };
      if (name === "@/utils/community") return { parseCommunityFeed };
      throw new Error(`Unexpected dependency: ${name}`);
    },
    localStorage: {
      getItem: (key) => storage.get(key) ?? null,
      setItem: (key, value) => storage.set(key, value),
    },
    JSON,
    fetch: async () => ({ ok: true, json: async () => bundled }),
  };
  vm.runInNewContext(source, context);
  return { service: context.exports.CommunityService, requested, storage };
};

test("the published config repository takes precedence and caches its own list", async () => {
  const { service, requested, storage } = setup([published], {
    [legacyCache]: bundled,
  });
  const result = await service.retrieveFeed();
  assert.equal(result.feed.rewards.length, 0);
  assert.equal(result.stale, false);
  assert.deepEqual(requested, repositories.slice(0, 1));
  assert.deepEqual(JSON.parse(storage.get(publishedCache)), result.feed);
});

test("a new client tries legacy repositories before an old cached list", async () => {
  const { service, requested } = setup([null, null, bundled], {
    [legacyCache]: bundled,
  });
  const result = await service.retrieveFeed();
  assert.equal(result.stale, false);
  assert.equal(result.preview, false);
  assert.deepEqual(requested, repositories);
});

test("invalid responses cannot hide a valid legacy backup", async () => {
  const { service, requested } = setup([{}, {}, bundled]);
  assert.equal((await service.retrieveFeed()).stale, false);
  assert.deepEqual(requested, repositories);
});

test("an offline client keeps an authoritative empty list after withdrawal", async () => {
  const { service, requested } = setup([null, bundled], {
    [publishedCache]: published,
    [legacyCache]: bundled,
  });
  const result = await service.retrieveFeed();
  assert.equal(result.feed.rewards.length, 0);
  assert.equal(result.stale, true);
  assert.deepEqual(requested, repositories.slice(0, 1));
});

test("an offline client without a published cache uses the last legacy list", async () => {
  const { service, requested } = setup([null, null, null], {
    [legacyCache]: bundled,
  });
  const result = await service.retrieveFeed();
  assert.equal(result.stale, true);
  assert.deepEqual(requested, repositories);
  assert.deepEqual(result.feed, parseCommunityFeed(bundled));
});

test("a local preview does not overwrite a player's published cache", async () => {
  const { service, requested, storage } = setup(
    [],
    {
      [publishedCache]: published,
    },
    bundled
  );
  const original = storage.get(publishedCache);
  const result = await service.retrieveFeed();
  assert.equal(result.preview, true);
  assert.deepEqual(result.feed, parseCommunityFeed(bundled));
  assert.deepEqual(requested, []);
  assert.equal(storage.get(publishedCache), original);
});
