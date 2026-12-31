// Cloudflare Worker. The project, branch and path are never supplied by a caller.
const PROJECT = 90838392;
const FILE =
  "https://gitlab.com/api/v4/projects/" +
  PROJECT +
  "/repository/files/public%2Fcampus-server.json";
const MAX_BODY = 64 * 1024;
const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true });

const fields = [
  "schemaVersion",
  "serverName",
  "serverAddress",
  "minecraftVersion",
  "loader",
  "loaderVersion",
  "modpackVersion",
  "modpackUrl",
  "modpackSha256",
  "announcement",
  "maintenance",
  "currentRound",
  "nextRound",
  "roundState",
  "offlineSince",
];

function exactFields(obj, names) {
  return (
    obj &&
    typeof obj === "object" &&
    !Array.isArray(obj) &&
    Object.keys(obj).length === names.length &&
    names.every((name) => Object.hasOwn(obj, name))
  );
}

function validAddress(value) {
  if (!value) return true;
  if (/[\s\\/@?#\u0000-\u001f]/u.test(value)) return false;
  try {
    const host =
      value.includes(":") &&
      !value.startsWith("[") &&
      value.indexOf(":") !== value.lastIndexOf(":")
        ? "[" + value + "]"
        : value;
    const parsed = new URL("https://" + host);
    return !!parsed.hostname && !host.endsWith(":") && parsed.port !== "0";
  } catch {
    return false;
  }
}

function validClient(client, hasPack) {
  const limited = (s, max) =>
    typeof s === "string" && encoder.encode(s).length <= max;
  if (
    !exactFields(client, [
      "source",
      "name",
      "projectId",
      "fileId",
      "preload",
      "includedMods",
      "extraMods",
    ]) ||
    !["curseforge", "modrinth", "direct"].includes(client.source) ||
    !limited(client.name, 256) ||
    typeof client.preload !== "boolean" ||
    !Array.isArray(client.includedMods) ||
    client.includedMods.length > 2000 ||
    !Array.isArray(client.extraMods) ||
    client.extraMods.length > 100 ||
    (!hasPack &&
      (client.source !== "direct" ||
        client.extraMods.length ||
        client.includedMods.length))
  )
    return false;
  const pins = [client.projectId, client.fileId];
  if (
    !pins.every((id) =>
      client.source === "curseforge"
        ? Number.isSafeInteger(id) && id > 0
        : id === null
    )
  )
    return false;
  const names = new Set();
  const hashes = new Set();
  for (const file of client.includedMods) {
    if (!limited(file, 256) || !file || names.has(file.toLowerCase()))
      return false;
    names.add(file.toLowerCase());
  }
  for (const mod of client.extraMods) {
    if (
      !exactFields(mod, ["name", "fileName", "url", "sha1"]) ||
      !limited(mod.name, 256) ||
      !mod.name.trim() ||
      !limited(mod.fileName, 240) ||
      !/^(?![. ])[^\u0000-\u001f\u007f\\/:<>"|?*]+\.jar$/i.test(mod.fileName) ||
      names.has(mod.fileName.toLowerCase()) ||
      typeof mod.sha1 !== "string" ||
      !/^[a-f0-9]{40}$/i.test(mod.sha1) ||
      hashes.has(mod.sha1.toLowerCase()) ||
      !limited(mod.url, 2048)
    )
      return false;
    try {
      const url = new URL(mod.url);
      const forgeFile = /^\/files\/\d+\/\d{1,3}\/([^/]+)$/.exec(url.pathname);
      const fromCurseForge =
        ["edge", "mediafilez", "media"].some(
          (name) => url.origin === "https://" + name + ".forgecdn.net"
        ) &&
        !url.search &&
        !url.hash &&
        forgeFile &&
        decodeURIComponent(forgeFile[1]) === mod.fileName;
      const fromModrinth =
        url.origin === "https://cdn.modrinth.com" &&
        url.pathname.startsWith("/data/") &&
        /\.jar$/i.test(url.pathname);
      if (url.username || url.password || (!fromModrinth && !fromCurseForge))
        return false;
    } catch {
      return false;
    }
    names.add(mod.fileName.toLowerCase());
    hashes.add(mod.sha1.toLowerCase());
  }
  return true;
}

function validDraft(d) {
  if (
    !(
      exactFields(d, fields) ||
      (exactFields(d, [...fields, "client"]) &&
        validClient(d.client, !!d.modpackUrl))
    ) ||
    d.schemaVersion !== 1 ||
    typeof d.maintenance !== "boolean" ||
    !["none", "fabric", "forge", "neoforge", "quilt"].includes(d.loader) ||
    !["auto", "active", "ended"].includes(d.roundState)
  )
    return false;
  const text = (s, limit) => typeof s === "string" && [...s].length <= limit;
  const bytes = (s, limit) =>
    typeof s === "string" && encoder.encode(s).length <= limit;
  const round = (n) =>
    n === null || (Number.isInteger(n) && n > 0 && n <= 9999);
  if (
    !text(d.serverName, 120) ||
    !text(d.announcement, 4000) ||
    !bytes(d.serverAddress, 255) ||
    !validAddress(d.serverAddress) ||
    !bytes(d.minecraftVersion, 64) ||
    !bytes(d.loaderVersion, 64) ||
    !bytes(d.modpackVersion, 64) ||
    !bytes(d.modpackUrl, 2048) ||
    !round(d.currentRound) ||
    !round(d.nextRound) ||
    typeof d.modpackSha256 !== "string" ||
    !/^(?:[a-f0-9]{64})?$/i.test(d.modpackSha256)
  )
    return false;
  if (
    d.offlineSince !== null &&
    (typeof d.offlineSince !== "string" ||
      !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d)$/i.test(
        d.offlineSince
      ) ||
      !Number.isFinite(Date.parse(d.offlineSince)))
  )
    return false;
  if (d.modpackUrl) {
    try {
      const url = new URL(d.modpackUrl);
      if (
        !["https:", "http:"].includes(url.protocol) ||
        url.username ||
        url.password
      )
        return false;
    } catch {
      return false;
    }
  }
  return true;
}

function decode64(value) {
  return Uint8Array.from(atob(value), (c) => c.charCodeAt(0));
}

async function authorized(headers, data, ids) {
  const publicKey = headers.get("X-SAUMCL-Public-Key");
  const signature = headers.get("X-SAUMCL-Signature");
  if (publicKey?.length !== 44 || signature?.length !== 88) return false;
  try {
    const raw = decode64(publicKey);
    if (raw.length !== 32) return false;
    const digest = await crypto.subtle.digest("SHA-256", raw);
    const id = Array.from(new Uint8Array(digest), (n) =>
      n.toString(16).padStart(2, "0")
    ).join("");
    if (!ids.split(/[\s,]+/).includes(id)) return false;
    const key = await crypto.subtle.importKey("raw", raw, "Ed25519", false, [
      "verify",
    ]);
    return await crypto.subtle.verify(
      "Ed25519",
      key,
      decode64(signature),
      data
    );
  } catch {
    return false;
  }
}

async function readBody(request) {
  if (!request.body || Number(request.headers.get("content-length")) > MAX_BODY)
    return null;
  const reader = request.body.getReader();
  const bytes = new Uint8Array(MAX_BODY);
  let size = 0;
  while (true) {
    const { done, value } = await reader.read();
    if (done) return bytes.subarray(0, size);
    if (size + value.length > MAX_BODY) {
      await reader.cancel();
      return null;
    }
    bytes.set(value, size);
    size += value.length;
  }
}

function reply(status, result = null) {
  return Response.json(result, {
    status,
    headers: { "Cache-Control": "no-store" },
  });
}

async function update({ revision, draft }, token) {
  // Anonymous read also checks that players will be able to retrieve the file.
  const online = await fetch(FILE + "?ref=main", {
    redirect: "manual",
    headers: { "Cache-Control": "no-cache" },
  });
  if (online.status === 429) return reply(429);
  if (!online.ok) return reply(online.status === 404 ? 404 : 502);
  const file = await online.json();
  if (file.last_commit_id !== revision) return reply(409);
  if (
    file.encoding !== "base64" ||
    typeof file.content !== "string" ||
    file.content.length > 96 * 1024
  )
    return reply(502);
  const current = JSON.parse(decoder.decode(decode64(file.content)));
  if (
    (exactFields(current, fields) ||
      exactFields(current, [...fields, "client"])) &&
    JSON.stringify(draft.client) === JSON.stringify(current.client) &&
    fields.every((k) => draft[k] === current[k])
  ) {
    return reply(200, "unchanged");
  }
  const content = JSON.stringify(draft, null, 2) + "\n";
  if (encoder.encode(content).length > MAX_BODY) return reply(422);
  const saved = await fetch(FILE, {
    method: "PUT",
    redirect: "manual",
    headers: { "Content-Type": "application/json", "PRIVATE-TOKEN": token },
    body: JSON.stringify({
      branch: "main",
      commit_message: "chore: publish campus server configuration",
      last_commit_id: revision,
      content,
    }),
  });
  if (saved.status === 200) return reply(200, "updated");
  if ([400, 409].includes(saved.status)) return reply(409);
  return reply(saved.status === 429 ? 429 : 502);
}

const publisher = {
  async fetch(request, env) {
    try {
      const url = new URL(request.url);
      if (url.pathname !== "/publish" || url.search) return reply(404);
      if (request.method !== "POST") return reply(405);
      if (request.headers.get("content-type") !== "application/json")
        return reply(415);
      if (!env.GITLAB_TOKEN) return reply(503);
      if (!env.PUBLISHER_IDS) return reply(403);
      const bytes = await readBody(request);
      if (!bytes) return reply(413);
      if (!(await authorized(request.headers, bytes, env.PUBLISHER_IDS)))
        return reply(403);
      let body;
      try {
        body = JSON.parse(decoder.decode(bytes));
      } catch {
        return reply(422);
      }
      if (
        !exactFields(body, [
          "scope",
          "projectId",
          "revision",
          "issuedAt",
          "draft",
        ]) ||
        body.scope !== "saumcl-campus-publish-v1" ||
        body.projectId !== PROJECT ||
        typeof body.revision !== "string" ||
        !/^(?:[a-f0-9]{40}|[a-f0-9]{64})$/.test(body.revision) ||
        !validDraft(body.draft)
      )
        return reply(422);
      if (
        !Number.isSafeInteger(body.issuedAt) ||
        Math.abs(Math.floor(Date.now() / 1000) - body.issuedAt) > 120
      )
        return reply(412);
      return await update(body, env.GITLAB_TOKEN);
    } catch {
      // Never return GitLab diagnostics, credentials or request bodies to a client.
      return reply(502);
    }
  },
};

export default publisher;
