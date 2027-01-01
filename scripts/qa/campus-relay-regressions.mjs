import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, randomUUID, sign } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { campusPublication } from "../../src/utils/campus-publishing.ts";
import { newCampusClient } from "../../src/utils/home-servers.ts";
import keys from "../maintenance/keys.js";
import relay from "../maintenance/relay/worker.mjs";

const profile = JSON.parse(
  readFileSync(new URL("../../public/campus-server.json", import.meta.url))
);
const api =
  "https://gitlab.com/api/v4/projects/90838392/repository/files/public%2Fcampus-server.json";
const relayUrl = "https://example.invalid/publish";
const revision = "a".repeat(40);
const client = generateKeyPairSync("ed25519");
const pub = Buffer.from(
  client.publicKey.export({ format: "jwk" }).x,
  "base64url"
);
const id = createHash("sha256").update(pub).digest("hex");
const env = { GITLAB_TOKEN: randomUUID(), PUBLISHER_IDS: id };

function payload(draft = profile) {
  return {
    scope: "saumcl-campus-publish-v1",
    projectId: 90838392,
    revision,
    issuedAt: Math.floor(Date.now() / 1000),
    draft,
  };
}
function request(data, changed, path = relayUrl) {
  const raw = JSON.stringify(data);
  const signature = sign(null, Buffer.from(raw), client.privateKey);
  return new Request(path, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "X-SAUMCL-Public-Key": pub.toString("base64"),
      "X-SAUMCL-Signature": signature.toString("base64"),
    },
    body: changed ?? raw,
  });
}

function fakeRepository(
  t,
  writeStatus = 200,
  getStatus = 200,
  file = api,
  initial = profile
) {
  let current = structuredClone(initial);
  let last = revision;
  const seen = [];
  t.mock.method(globalThis, "fetch", async (url, init) => {
    assert.equal(init.redirect, "manual");
    const headers = new Headers(init.headers);
    assert.ok(!headers.has("x-saumcl-signature"));
    if (init.method !== "PUT") {
      assert.equal(url, file + "?ref=main");
      assert.ok(!headers.has("private-token"));
      seen.push("get");
      return Response.json(
        {
          encoding: "base64",
          last_commit_id: last,
          content: Buffer.from(JSON.stringify(current)).toString("base64"),
        },
        { status: getStatus }
      );
    }
    assert.equal(url, file);
    assert.ok(headers.get("private-token") === env.GITLAB_TOKEN);
    const body = JSON.parse(init.body);
    assert.equal(body.branch, "main");
    assert.equal(body.last_commit_id, last);
    assert.ok(!init.body.includes(env.GITLAB_TOKEN));
    assert.ok(!init.body.includes(id));
    seen.push("put");
    if (writeStatus === 200) {
      current = JSON.parse(body.content);
      last = "b".repeat(40);
    }
    return Response.json(
      { diagnostic: env.GITLAB_TOKEN },
      { status: writeStatus }
    );
  });
  return {
    seen,
    get profile() {
      return current;
    },
  };
}

const communityFile = api.replace("campus-server.json", "community.json");
const communityUrl = relayUrl + "/community";
const community = JSON.parse(
  readFileSync(new URL("../../public/community.json", import.meta.url))
);
const reward = {
  id: "qa-reward",
  title: "Test cape",
  description: "Complete the in-game event.",
  kind: "cape",
  edition: "both",
  sourceUrl: "https://www.minecraft.net/en-us/article/qa-reward",
  claimUrl: "https://www.minecraft.net/en-us/article/qa-reward",
  startsAt: "2026-12-27T02:00:00+08:00",
  earnUntil: "2027-01-03T15:59:00+08:00",
  redeemUntil: null,
  requiresCode: false,
  noEndDate: false,
};

function rewardPublication(offer, rev = revision) {
  return {
    ...payload({ id: reward.id, offer }),
    scope: "saumcl-community-publish-v1",
    revision: rev,
  };
}

test("publish and withdraw the selected reward without replacing other rewards or links", async (t) => {
  const other = { ...reward, id: "another-reward", title: "Other cape" };
  const initial = { ...community, rewards: [other] };
  const repo = fakeRepository(t, 200, 200, communityFile, initial);
  const read = () => relay.fetch(new Request(communityUrl), env);
  const write = (data) => relay.fetch(request(data, null, communityUrl), env);

  assert.deepEqual(await (await read()).json(), { revision, rewards: [other] });
  assert.equal(
    await (await write(rewardPublication(reward))).json(),
    "updated"
  );
  assert.deepEqual(repo.profile, { ...initial, rewards: [other, reward] });
  const online = await (await read()).json();
  assert.deepEqual(online.rewards, [other, reward]);
  assert.equal(
    await (await write(rewardPublication(reward, online.revision))).json(),
    "unchanged"
  );
  assert.equal((await write(rewardPublication(null))).status, 409);
  assert.deepEqual(repo.profile.rewards, [other, reward]);
  assert.equal(
    await (await write(rewardPublication(null, online.revision))).json(),
    "updated"
  );
  assert.deepEqual(repo.profile, initial);
  assert.equal(repo.seen.filter((operation) => operation === "put").length, 2);
});

test("invalid, unauthorized and failed reward updates preserve the public file", async (t) => {
  const repo = fakeRepository(t, 403, 200, communityFile, community);
  const data = rewardPublication(reward);
  for (const [url, settings, body, expected] of [
    [relayUrl, env, data, 422],
    [communityUrl, { ...env, PUBLISHER_IDS: "b".repeat(64) }, data, 403],
    [
      communityUrl,
      env,
      rewardPublication({ ...reward, reviewedAt: null }),
      422,
    ],
    [
      communityUrl,
      env,
      rewardPublication({ ...reward, earnUntil: "2027-02-30" }),
      422,
    ],
    [
      communityUrl,
      env,
      rewardPublication({ ...reward, claimUrl: "file:///test" }),
      422,
    ],
  ]) {
    assert.equal(
      (await relay.fetch(request(body, null, url), settings)).status,
      expected
    );
  }
  assert.deepEqual(repo.seen, []);
  assert.equal(
    (await relay.fetch(request(data, null, communityUrl), env)).status,
    502
  );
  assert.deepEqual(repo.profile, community);
});

test("pinned public packs round-trip while local files and malformed additions never reach GitLab", async (t) => {
  const repo = fakeRepository(t);
  const mod = {
    name: "Extra",
    fileName: "extra.jar",
    sha1: "a".repeat(40),
    url: "https://cdn.modrinth.com/data/sample/versions/v1/extra.jar",
  };
  const pack = {
    source: "curseforge",
    projectId: 12,
    fileId: 34,
    name: "Sample",
    preload: true,
    includedMods: ["base.jar"],
    extraMods: [mod],
  };
  const draft = {
    ...profile,
    modpackUrl: "https://example.invalid/sample.zip",
    modpackVersion: "1.0",
    modpackSha256: "c".repeat(64),
    client: pack,
  };
  for (const change of [
    { source: "local" },
    { fileId: null },
    { projectId: -1 },
    { preload: 1 },
    { unexpected: true },
    { includedMods: ["EXTRA.jar"] },
    { extraMods: [mod, mod] },
    ...[
      { url: "" },
      { fileName: "../evil.jar" },
      { sha1: "short" },
      { url: "https://example.invalid/extra.jar" },
      { url: "http://edge.forgecdn.net/files/12/3/extra.jar" },
      { url: "https://edge.forgecdn.net.example.invalid/files/12/3/extra.jar" },
      { url: "https://edge.forgecdn.net:8443/files/12/3/extra.jar" },
      { url: "https://edge.forgecdn.net/files/12/3/other.jar" },
      { url: "https://edge.forgecdn.net/files/12/3/extra.jar?private=1" },
      { url: "https://edge.forgecdn.net/files/12/3000/extra.jar" },
      { url: "https://edge.forgecdn.net/FILES/12/3/extra.jar" },
    ].map((patch) => ({ extraMods: [{ ...mod, ...patch }] })),
  ]) {
    const invalid = { ...draft, client: { ...pack, ...change } };
    assert.equal(
      (await relay.fetch(request(payload(invalid)), env)).status,
      422
    );
  }
  assert.deepEqual(repo.seen, []);
  assert.equal((await relay.fetch(request(payload(draft)), env)).status, 200);
  assert.deepEqual(repo.profile, draft);
  const repeat = { ...payload(draft), revision: "b".repeat(40) };
  assert.equal((await relay.fetch(request(repeat), env)).status, 200);
  assert.deepEqual(repo.seen, ["get", "put", "get"]);
  const changed = { ...draft, client: { ...pack, extraMods: [] } };
  assert.equal(
    (await relay.fetch(request({ ...repeat, draft: changed }), env)).status,
    200
  );
  assert.deepEqual(repo.profile, changed);
  const forgeMod = {
    ...mod,
    fileName: "addon 2.jar",
    url: "https://edge.forgecdn.net/files/12/3/addon%202.jar",
    sha1: "f".repeat(40),
  };
  const mixed = { ...draft, client: { ...pack, extraMods: [mod, forgeMod] } };
  assert.equal(
    (await relay.fetch(request({ ...repeat, draft: mixed }), env)).status,
    200
  );
  assert.deepEqual(repo.profile, mixed);
});

test("owner can verify a stable public ID from an issued grant, never a forged grant", () => {
  const pair = generateKeyPairSync("rsa", { modulusLength: 2048 });
  const trusted = [
    { id: keys.keyId(pair.publicKey), publicKey: pair.publicKey },
  ];
  const uuid = randomUUID();
  const grant = keys.createGrant(pair.privateKey, "QA", uuid);
  const code = keys.publisherId(grant, trusted);
  assert.match(code, /^[a-f0-9]{64}$/);
  assert.equal(keys.publisherId(grant + "\n", trusted), code);
  assert.notEqual(
    keys.publisherId(keys.createGrant(pair.privateKey, "QA", uuid), trusted),
    code
  );
  assert.throws(() => keys.publisherId(grant, []));
  assert.throws(() => keys.publisherId(grant.slice(0, -6), trusted));
});

test("revoked, unsigned, altered, oversized, expired or retargeted requests make no GitLab calls", async (t) => {
  const repo = fakeRepository(t);
  const data = payload();
  const noAccess = { ...env, PUBLISHER_IDS: "b".repeat(64) };
  for (const [req, settings, expected] of [
    [request(data), noAccess, 403],
    [request(data), {}, 503],
    [request(data), { ...env, PUBLISHER_IDS: "" }, 403],
    [
      new Request(relayUrl, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: "{}",
      }),
      env,
      403,
    ],
    [
      request(data, JSON.stringify({ ...data, revision: "f".repeat(40) })),
      env,
      403,
    ],
    [request(data, "x".repeat(65537)), env, 413],
    [request({ ...data, issuedAt: data.issuedAt - 180 }), env, 412],
    [request({ ...data, issuedAt: data.issuedAt + 180 }), env, 412],
    [request({ ...data, projectId: 88266251 }), env, 422],
    [request({ ...data, branch: "other" }), env, 422],
    [request({ ...data, scope: "other" }), env, 422],
    [request(data, null, relayUrl + "?path=other"), env, 404],
    [request({ ...data, revision: "" }), env, 422],
  ])
    assert.equal((await relay.fetch(req, settings)).status, expected);
  assert.deepEqual(repo.seen, []);
  assert.equal(globalThis.fetch.mock.callCount(), 0);
});

test("invalid public data is rejected before contacting GitLab", async (t) => {
  fakeRepository(t);
  for (const patch of [
    { announcement: "牛".repeat(4001) },
    { modpackUrl: "file:///game.zip" },
    { modpackUrl: "https://user@example.invalid/game.zip" },
    { modpackSha256: "x" },
    { serverAddress: "host:65536" },
    { serverAddress: "host:-1" },
    { serverAddress: "127.0.0.1:1:2" },
    { serverAddress: "host/path" },
    { currentRound: -1 },
    { offlineSince: "tomorrow" },
    { schemaVersion: 2 },
    { extraField: true },
    { loader: "invalid" },
    { maintenance: 0 },
  ]) {
    const response = await relay.fetch(
      request(payload({ ...profile, ...patch })),
      env
    );
    assert.equal(response.status, 422);
  }
  assert.equal(globalThis.fetch.mock.callCount(), 0);
});

test("same contents are skipped, a reviewed change writes once, and replay is refused", async (t) => {
  const repo = fakeRepository(t);
  assert.equal(
    await (await relay.fetch(request(payload()), env)).json(),
    "unchanged"
  );
  const update = payload({
    ...profile,
    serverAddress: "[2001:db8::1]:25565",
    announcement: "寒假测试 🐮",
    maintenance: false,
  });
  const req = request(update);
  const replay = req.clone();
  const response = await relay.fetch(req, {
    ...env,
    PUBLISHER_IDS: "b".repeat(64) + "\n" + id,
  });
  assert.equal(response.status, 200);
  assert.equal(await response.json(), "updated");
  assert.deepEqual(repo.profile, update.draft);
  assert.equal((await relay.fetch(replay, env)).status, 409);
  assert.deepEqual(repo.seen, ["get", "get", "put", "get"]);
});

test("unreadable public configuration blocks writes", async (t) => {
  const repo = fakeRepository(t, 200, 404);
  const resp = await relay.fetch(
    request(payload({ ...profile, announcement: "QA" })),
    env
  );
  assert.equal(resp.status, 404);
  assert.deepEqual(repo.seen, ["get"]);
});

test("an emergency notice keeps the published pack and cannot replay over a later revision", async (t) => {
  const repo = fakeRepository(t);
  const live = {
    ...profile,
    serverAddress: "live.example.invalid",
    modpackVersion: "1",
    modpackUrl: "https://example.invalid/unavailable.mrpack",
    maintenance: false,
  };
  assert.equal((await relay.fetch(request(payload(live)), env)).status, 200);
  const staged = {
    ...profile,
    modpackVersion: "2",
    modpackSha256: "f".repeat(64),
    client: { ...newCampusClient(), source: "local" },
    announcement: "Closed",
    roundState: "ended",
    maintenance: true,
  };
  const { profile: notice } = campusPublication(repo.profile, staged, [
    "announcement",
  ]);
  const stale = await relay.fetch(request(payload(notice)), env);
  assert.equal(stale.status, 409);
  assert.deepEqual(repo.profile, live);
  const fresh = { ...payload(notice), revision: "b".repeat(40) };
  assert.equal((await relay.fetch(request(fresh), env)).status, 200);
  assert.deepEqual(repo.profile, { ...live, announcement: "Closed" });
  assert.deepEqual(repo.seen, ["get", "put", "get", "get", "put"]);
});

for (const [upstream, expected] of [
  [307, 502],
  [400, 409],
  [409, 409],
  [429, 429],
  [401, 502],
  [500, 502],
]) {
  test(
    "GitLab " +
      upstream +
      " returns a bounded error and never leaks diagnostics",
    async (t) => {
      const repo = fakeRepository(t, upstream);
      const changed = payload({ ...profile, announcement: "QA" });
      const resp = await relay.fetch(request(changed), env);
      assert.equal(resp.status, expected);
      assert.equal(await resp.text(), "null");
      assert.deepEqual(repo.seen, ["get", "put"]);
    }
  );
}
