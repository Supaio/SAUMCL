import assert from "node:assert/strict";
import fs from "node:fs";
import { test } from "node:test";
import {
  CAMPUS_OFFLINE_END_MS,
  buildHomeServers,
  campusClientIdentity,
  campusInstanceCandidates,
  campusInstanceKey,
  campusJoinBlock,
  campusModConflict,
  campusModSource,
  campusRoundEnded,
  canPreloadCampus,
  hasCampusPack,
  hasLocalFiles,
  newCampusClient,
  observeCampus,
  parseCampusProfile,
  selectCampusInstance,
} from "../../src/utils/home-servers.ts";

const profile = JSON.parse(
  fs.readFileSync(new URL("../../public/campus-server.json", import.meta.url))
);
const campus = { ...profile, serverAddress: "campus.example.invalid:25566" };
const start = Date.UTC(2026, 9, 24);
const instance = (id) => ({ id, name: id, version: "1.21.8" });
const server = (ip) => ({ ip, name: "服务器", iconSrc: "" });
const installed = (id, fields = {}) => ({
  ...instance(id),
  modLoader: { loaderType: "Unknown", status: "Installed", version: "" },
  ...fields,
});

test("the preview can preload local packs but public profiles cannot point to local files", () => {
  const local = {
    ...campus,
    maintenance: true,
    modpackVersion: "1",
    modpackSha256: "f".repeat(64),
    modpackUrl: "",
    client: { ...newCampusClient(), source: "local" },
  };
  assert.ok(hasCampusPack(local));
  assert.ok(hasLocalFiles(local));
  assert.ok(canPreloadCampus(local));
  assert.equal(parseCampusProfile(local), null);
  assert.equal(
    canPreloadCampus({ ...local, client: { ...local.client, preload: false } }),
    false
  );
  assert.equal(hasCampusPack({ ...local, modpackSha256: "" }), false);
  const remote = {
    ...local,
    modpackUrl: "https://example.invalid/client.zip",
    client: {
      ...newCampusClient(),
      source: "curseforge",
      projectId: 12,
      fileId: 34,
      includedMods: ["Base.jar"],
    },
  };
  assert.deepEqual(parseCampusProfile(remote)?.client, remote.client);
  assert.equal(hasLocalFiles(remote), false);
  const localMod = {
    name: "Sample",
    fileName: "sample.jar",
    url: "",
    sha1: "c".repeat(40),
  };
  const mixed = {
    ...remote,
    client: { ...remote.client, extraMods: [localMod] },
  };
  assert.equal(hasLocalFiles(mixed), true);
  assert.equal(parseCampusProfile(mixed), null);
  assert.equal(
    parseCampusProfile({
      ...remote,
      client: { ...remote.client, includedMods: [false] },
    }),
    null
  );
});

test("a public client can mix Modrinth and CurseForge additions with exact file names", () => {
  const mod = {
    name: "Sample",
    fileName: "sample 2.jar",
    url: "https://mediafilez.forgecdn.net/files/123/4/sample%202.jar",
    sha1: "a".repeat(40),
  };
  const other = {
    name: "Base",
    fileName: "base.jar",
    url: "https://cdn.modrinth.com/data/example/versions/1/base.jar",
    sha1: "f".repeat(40),
  };
  const client = { ...newCampusClient(), extraMods: [mod, other] };
  const draft = {
    ...campus,
    client,
    modpackUrl: "https://example.invalid/pack.zip",
  };
  assert.equal(campusModSource(mod.url, mod.fileName), "CurseForge");
  assert.equal(campusModSource(other.url, other.fileName), "Modrinth");
  assert.deepEqual(parseCampusProfile(draft)?.client, client);
  for (const url of [
    mod.url + "?ref=x",
    mod.url.replace("net", "net.invalid"),
    mod.url.replace("sample", "another"),
    mod.url.replace("%20", "%XX"),
    mod.url.replace("https:", "http:"),
  ]) {
    const invalid = { ...client, extraMods: [{ ...mod, url }] };
    assert.equal(parseCampusProfile({ ...draft, client: invalid }), null);
  }
});

test("mod lists detect duplicates and only file changes invalidate the installed client", () => {
  const a = { name: "A", fileName: "a.jar", sha1: "a".repeat(40), url: "" };
  const b = { name: "B", fileName: "b.jar", sha1: "b".repeat(40), url: "" };
  const client = {
    ...newCampusClient(),
    includedMods: ["base.jar"],
    extraMods: [a],
  };
  assert.equal(
    campusModConflict(client, { ...b, fileName: "BASE.JAR" }),
    "inPack"
  );
  for (const change of [
    { fileName: "A.jar" },
    { sha1: a.sha1.toUpperCase() },
    { name: "a" },
  ])
    assert.equal(campusModConflict(client, { ...b, ...change }), "duplicate");
  assert.equal(campusModConflict(client, b), null);
  const identity = (extraMods) =>
    campusClientIdentity({ ...campus, client: { ...client, extraMods } });
  assert.equal(identity([]), campusClientIdentity(campus));
  assert.equal(identity([a, b]), identity([b, { ...a, name: "Label" }]));
  assert.notEqual(identity([a]), identity([b]));
  assert.notEqual(identity([a]), identity([{ ...a, sha1: b.sha1 }]));
  assert.notEqual(identity([a]), identity([{ ...a, fileName: b.fileName }]));
  assert.notEqual(
    campusInstanceKey(campus),
    campusInstanceKey({ ...campus, client })
  );
});

test("the banner and tile use the same checks before joining campus", () => {
  const open = { ...campus, maintenance: false };
  const current = installed("ready");
  const ready = {
    ended: false,
    loading: false,
    candidates: [current],
    current,
  };
  assert.equal(campusJoinBlock(open, ready), null);
  assert.equal(
    campusJoinBlock({ ...open, serverAddress: "" }, ready),
    "addressPending"
  );
  assert.equal(
    campusJoinBlock({ ...open, maintenance: true }, ready),
    "maintenance"
  );
  assert.equal(
    campusJoinBlock({ ...open, roundState: "ended" }, ready),
    "status.ended"
  );
  assert.equal(
    campusJoinBlock(open, { ...ready, ended: true }),
    "status.ended"
  );
  assert.equal(campusJoinBlock(open, { ...ready, loading: true }), "loading");
  const empty = { ...ready, current: undefined, candidates: [] };
  assert.equal(campusJoinBlock(open, empty), "noCampusInstance");
  assert.equal(
    campusJoinBlock(open, { ...ready, current: undefined }),
    "chooseCampusInstance"
  );
  const pack = { ...open, modpackUrl: "https://example.invalid/pack.zip" };
  assert.equal(campusJoinBlock(pack, empty), "packVersionRequired");
  assert.equal(
    campusJoinBlock({ ...pack, modpackVersion: "20.1" }, empty),
    null
  );
});

test("maintenance can offer a pack before the server address is known, without allowing a join", () => {
  const draft = {
    ...profile,
    maintenance: true,
    currentRound: 20,
    roundState: "auto",
    serverAddress: "",
    modpackUrl: "https://example.invalid/client.mrpack",
    modpackVersion: "20.1",
  };
  assert.equal(canPreloadCampus(draft), true);
  assert.equal(
    campusJoinBlock(draft, { ended: false, loading: false, candidates: [] }),
    "maintenance"
  );
  for (const change of [
    { roundState: "ended" },
    { modpackVersion: " " },
    { modpackUrl: "" },
    { maintenance: false },
  ]) {
    assert.equal(canPreloadCampus({ ...draft, ...change }), false);
  }
  const opened = {
    ...draft,
    maintenance: false,
    serverAddress: campus.serverAddress,
  };
  assert.equal(canPreloadCampus(opened), false);
  assert.equal(campusClientIdentity(draft), campusClientIdentity(opened));
  assert.equal(
    campusJoinBlock(opened, { ended: false, loading: false, candidates: [] }),
    null
  );
});

test("managed client identity follows pack content while address-only changes reuse it", () => {
  const configured = {
    ...campus,
    modpackVersion: "20.1",
    modpackUrl: "https://example.invalid/client.mrpack",
    modpackSha256: "a".repeat(64),
  };
  const identity = campusClientIdentity(configured);
  assert.equal(
    campusClientIdentity({
      ...configured,
      serverAddress: "other.example.invalid:25566",
      announcement: "New address",
      modpackUrl: "https://mirror.example.invalid/client.mrpack",
    }),
    identity
  );
  assert.notEqual(
    campusClientIdentity({ ...configured, modpackVersion: "20.2" }),
    identity
  );
  assert.notEqual(
    campusClientIdentity({ ...configured, currentRound: 21 }),
    identity
  );
  assert.notEqual(
    campusClientIdentity({ ...configured, modpackSha256: "b".repeat(64) }),
    identity
  );
});

test("old shared configuration accepts missing checksum while malformed hashes are rejected", () => {
  const legacy = { ...campus };
  delete legacy.modpackSha256;
  assert.equal(parseCampusProfile(legacy).modpackSha256, "");
  assert.equal(
    parseCampusProfile({ ...campus, modpackSha256: "incomplete" }),
    null
  );
  assert.equal(
    parseCampusProfile({ ...campus, modpackSha256: "a".repeat(64) })
      .modpackSha256,
    "a".repeat(64)
  );
});

test("campus launch can use an installed instance without a saved multiplayer entry", () => {
  const target = installed("campus-client");
  const profile = { ...campus, minecraftVersion: "1.21.8" };
  assert.deepEqual(buildHomeServers(profile, [])[0].instances, []);
  const candidates = campusInstanceCandidates(profile, [target]);
  assert.equal(selectCampusInstance(candidates)?.id, target.id);
});

test("campus candidates reject mismatched game, loader and pack versions", () => {
  const profile = {
    ...campus,
    minecraftVersion: "1.21.8",
    loader: "fabric",
    loaderVersion: "0.16.14",
    modpackVersion: "20.1",
  };
  const client = installed("campus", {
    modLoader: {
      loaderType: "Fabric",
      status: "Installed",
      version: "0.16.14",
    },
    modpackVersion: "20.1",
  });
  const wrongClients = [
    {
      ...client,
      id: "incomplete",
      modLoader: { ...client.modLoader, status: "Installing" },
    },
    { ...client, id: "game", version: "1.21.7" },
    installed("vanilla", { modpackVersion: "20.1" }),
    {
      ...client,
      id: "loader",
      modLoader: { ...client.modLoader, version: "0.16.13" },
    },
    { ...client, id: "pack", modpackVersion: "19.1" },
    { ...client, id: "unknown-pack", modpackVersion: undefined },
  ];
  assert.deepEqual(
    campusInstanceCandidates(profile, [...wrongClients, client]),
    [client]
  );
  assert.deepEqual(campusInstanceCandidates(profile, wrongClients), []);
});

test("legacy Forge and Cleanroom clients can be selected for a Forge campus server", () => {
  const profile = { ...campus, minecraftVersion: "1.7.10", loader: "forge" };
  const clients = ["LegacyForge", "Cleanroom", "Forge"].map((loaderType) =>
    installed(loaderType, {
      version: "1.7.10",
      modLoader: { loaderType, status: "Installed" },
    })
  );
  assert.deepEqual(campusInstanceCandidates(profile, clients), clients);
});

test("campus selection remembers an explicit choice and does not guess among multiple clients", () => {
  const clients = [installed("first"), installed("second")];
  assert.equal(selectCampusInstance(clients), undefined);
  assert.equal(selectCampusInstance(clients, "second", "first")?.id, "second");
  assert.equal(selectCampusInstance(clients, "removed", "first")?.id, "first");
  assert.equal(
    selectCampusInstance(clients, "removed", "unrelated"),
    undefined
  );
  assert.equal(selectCampusInstance([clients[1]], "removed")?.id, "second");
  assert.equal(selectCampusInstance([], "removed"), undefined);
});

test("campus instance binding is invalidated by a new address, round or client requirements", () => {
  const key = campusInstanceKey(campus);
  assert.equal(campusInstanceKey({ ...campus, serverName: "更名" }), key);
  assert.equal(
    campusInstanceKey({
      ...campus,
      serverAddress: campus.serverAddress.toUpperCase(),
    }),
    key
  );
  for (const change of [
    { serverAddress: "new.example.invalid" },
    { currentRound: 20 },
    { minecraftVersion: "1.21.8" },
    { loader: "fabric" },
    { loaderVersion: "0.16.14" },
    { modpackVersion: "20.1" },
  ]) {
    assert.notEqual(campusInstanceKey({ ...campus, ...change }), key);
  }
});

test("campus stays first with no configured address and next round is 20", () => {
  const rows = buildHomeServers(profile, []);
  assert.equal(rows.length, 1);
  assert.equal(rows[0].campus, true);
  assert.equal(rows[0].address, "");
  assert.equal(profile.nextRound, 20);
  assert.ok(!campusRoundEnded(profile, false, null, start));
});

test("servers merge across instances without losing instance choices or the pinned entry", () => {
  const rows = buildHomeServers(campus, [
    {
      instance: instance("first"),
      servers: [server("other.example.invalid"), server(campus.serverAddress)],
    },
    {
      instance: instance("second"),
      servers: [server("OTHER.example.invalid"), server(campus.serverAddress)],
    },
  ]);
  assert.equal(rows.length, 2);
  assert.equal(rows[0].campus, true);
  assert.deepEqual(
    rows[0].instances.map(({ id }) => id),
    ["first", "second"]
  );
  assert.deepEqual(
    rows[1].instances.map(({ id }) => id),
    ["first", "second"]
  );
});

test("explicit default port remains distinct from a bare hostname which may use SRV", () => {
  const rows = buildHomeServers(campus, [
    {
      instance: instance("first"),
      servers: [
        server("other.example.invalid"),
        server("other.example.invalid:25565"),
      ],
    },
  ]);
  assert.equal(rows.length, 3);
});

test("short failures stay offline, more than 48 hours marks ended, recovery resets it", () => {
  let observation = observeCampus(campus, null, false, start);
  assert.ok(!campusRoundEnded(campus, false, observation, start));
  assert.ok(
    !campusRoundEnded(campus, false, observation, start + CAMPUS_OFFLINE_END_MS)
  );
  observation = observeCampus(
    campus,
    observation,
    false,
    start + CAMPUS_OFFLINE_END_MS + 1
  );
  assert.ok(
    campusRoundEnded(
      campus,
      false,
      observation,
      start + CAMPUS_OFFLINE_END_MS + 1
    )
  );
  observation = observeCampus(
    campus,
    observation,
    true,
    start + CAMPUS_OFFLINE_END_MS + 2
  );
  assert.equal(observation.firstOfflineAt, null);
  assert.ok(
    !campusRoundEnded(
      campus,
      true,
      observation,
      start + CAMPUS_OFFLINE_END_MS + 2
    )
  );
});

test("changing address or round starts a fresh observation", () => {
  const previous = observeCampus(campus, null, false, start);
  const later = start + CAMPUS_OFFLINE_END_MS + 1;
  for (const change of [
    { serverAddress: "new.example.invalid" },
    { currentRound: 20 },
    { nextRound: 21 },
  ]) {
    const next = { ...campus, ...change };
    assert.ok(!campusRoundEnded(next, false, previous, later));
    const observation = observeCampus(next, previous, false, later);
    assert.equal(observation.firstOfflineAt, later);
  }
});

test("published offline timestamp gives a new player the shared 48-hour state", () => {
  const shared = { ...campus, offlineSince: new Date(start).toISOString() };
  const later = start + CAMPUS_OFFLINE_END_MS + 1;
  let observation = observeCampus(shared, null, false, later);
  assert.ok(campusRoundEnded(shared, false, observation, later));
  observation = observeCampus(shared, observation, true, later + 1);
  observation = observeCampus(shared, observation, false, later + 2);
  assert.equal(observation.firstOfflineAt, later + 2);
  assert.ok(!campusRoundEnded(shared, false, observation, later + 2));
});

test("explicit maintainer status overrides automatic detection", () => {
  const observation = observeCampus(campus, null, false, start);
  assert.ok(
    campusRoundEnded(
      { ...campus, roundState: "ended" },
      true,
      observation,
      start
    )
  );
  assert.ok(
    !campusRoundEnded(
      { ...campus, roundState: "active" },
      false,
      observation,
      start + CAMPUS_OFFLINE_END_MS + 1
    )
  );
  assert.ok(
    !campusRoundEnded(
      campus,
      undefined,
      observation,
      start + CAMPUS_OFFLINE_END_MS + 1
    )
  );
});

test("invalid or future local clock records cannot immediately mark a round ended", () => {
  const previous = observeCampus(
    campus,
    null,
    false,
    start + CAMPUS_OFFLINE_END_MS
  );
  const observation = observeCampus(campus, previous, false, start);
  assert.equal(observation.firstOfflineAt, start);
  assert.ok(!campusRoundEnded(campus, false, observation, start));
});

test("published configuration validates round fields and excludes unknown fields", () => {
  assert.equal(parseCampusProfile(profile).nextRound, 20);
  assert.equal(parseCampusProfile({ ...profile, nextRound: "20" }), null);
  assert.equal(parseCampusProfile({ ...profile, roundState: "maybe" }), null);
  assert.equal(
    parseCampusProfile({ ...profile, offlineSince: "invalid" }),
    null
  );
  assert.ok(
    !("unrelated" in parseCampusProfile({ ...profile, unrelated: "ignored" }))
  );
});
