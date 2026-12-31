import assert from "node:assert/strict";
import fs from "node:fs";
import { test } from "node:test";
import vm from "node:vm";
import ts from "typescript";
import {
  campusChanges,
  campusPackFiles,
  campusPublication,
} from "../../src/utils/campus-publishing.ts";
import {
  campusJoinBlock,
  canPreloadCampus,
  newCampusClient,
  parseCampusProfile,
} from "../../src/utils/home-servers.ts";

const profile = JSON.parse(
  fs.readFileSync(new URL("../../public/campus-server.json", import.meta.url))
);
const compile = (file) =>
  ts.transpileModule(fs.readFileSync(new URL(file, import.meta.url), "utf8"), {
    compilerOptions: {
      module: ts.ModuleKind.CommonJS,
      target: ts.ScriptTarget.ES2022,
    },
  }).outputText;
const source = compile("../../src/services/home-servers.ts");
const maintenanceSource = compile("../../src/services/maintenance.ts");

const setup = (projectId = 0, relayUrl = "https://example.org/publish") => {
  const state = {
    preview: null,
    remote: async () => profile,
    cached: null,
    bundled: profile,
    requests: 0,
  };
  const events = [];
  const window = {
    dispatchEvent(event) {
      events.push(event);
      if (event.type === maintenance.exports.CAMPUS_PREVIEW_CHANGED_EVENT)
        state.refresh = context.exports.HomeServersService.retrieveCampus(true);
    },
  };
  const maintenance = {
    exports: {},
    window,
    Event,
    require(name) {
      if (name === "@/services/community") return {};
      if (name !== "@tauri-apps/api/core") throw new Error(name);
      return {
        Channel: class {},
        invoke: async (command, args) => {
          switch (command) {
            case "check_campus_draft":
              assert.equal(args.draft, state.checkedDraft);
              args.progress.onmessage({ checked: 0, total: 1 });
              args.progress.onmessage({ checked: 1, total: 1 });
              return { checked: 1, issues: [] };
            case "cancel_campus_check":
              state.cancelled = true;
              return;
            case "preview_campus_hosting":
              state.hostingSteps.push(args.step);
              assert.equal(args.draft, state.hostingInput);
              if (state.hostingError) throw state.hostingError;
              return { step: args.step, files: [], externalFiles: 0 };
            case "retrieve_campus_preview":
              return state.preview;
            case "apply_campus_preview":
              if (state.clearError) throw state.clearError;
              state.preview = args.draft;
              return;
            case "save_campus_draft":
              if (state.saveError) throw state.saveError;
              state.saved = args.draft;
              return;
            case "publish_campus_draft":
              if (state.publishError) throw state.publishError;
              state.remote = async () => args.draft;
              return state.result ?? "updated";
            default:
              throw new Error(command);
          }
        },
      };
    },
  };
  vm.runInNewContext(maintenanceSource, maintenance);
  const context = {
    exports: {},
    require(name) {
      if (name === "../../public/campus-publisher.json")
        return { default: { projectId, relayUrl } };
      if (name === "@tauri-apps/api/core")
        return {
          invoke: async () => {
            state.requests++;
            return state.remote();
          },
        };
      if (name === "@/services/instance") return { InstanceService: {} };
      if (name === "@/services/maintenance") return maintenance.exports;
      if (name === "@/utils/home-servers") return { parseCampusProfile };
      throw new Error(`Unexpected dependency: ${name}`);
    },
    CustomEvent: class {
      constructor(type, options) {
        this.type = type;
        this.detail = options.detail;
      }
    },
    window,
    localStorage: {
      getItem: (key) => {
        state.readKey = key;
        return JSON.stringify(state.cached);
      },
      setItem: (key, value) => {
        state.writtenKey = key;
        state.cached = JSON.parse(value);
      },
    },
    fetch: async () => ({ ok: true, json: async () => state.bundled }),
  };
  vm.runInNewContext(source, context);
  return {
    state,
    events,
    service: context.exports.HomeServersService,
    maintenance: maintenance.exports.MaintenanceService,
  };
};

test("preflight forwards progress and cancellation without saving or publishing", async () => {
  const { state, events, maintenance } = setup(90838392);
  const updates = [];
  state.checkedDraft = { ...profile, modpackVersion: "1.0" };
  const result = await maintenance.checkDraft(state.checkedDraft, (update) =>
    updates.push(update.checked)
  );
  assert.deepEqual(updates, [0, 1]);
  assert.equal(result.issues.length, 0);
  await maintenance.cancelCheck();
  assert.equal(state.cancelled, true);
  assert.equal(state.saved, undefined);
  assert.equal(await state.remote(), profile);
  assert.deepEqual(events, []);
});

test("local hosting checks, failure and retry never publish or replace an active preview", async () => {
  const { state, events, maintenance } = setup(90838392);
  const selected = { ...profile, modpackVersion: "test" };
  state.hostingInput = selected;
  state.hostingSteps = [];
  state.preview = profile;
  await maintenance.previewHosting(selected, "check");
  state.hostingError = "PACK_WRITE_FAILED";
  await assert.rejects(
    maintenance.previewHosting(selected, "upload"),
    (e) => e === "PACK_WRITE_FAILED"
  );
  state.hostingError = null;
  await maintenance.previewHosting(selected, "upload");
  const result = await maintenance.previewHosting(selected, "download");
  assert.equal(result.step, "download");
  assert.deepEqual(state.hostingSteps, [
    "check",
    "upload",
    "upload",
    "download",
  ]);
  assert.deepEqual(events, []);
  assert.equal(state.preview, profile);
  assert.equal(state.saved, undefined);
  assert.equal(await state.remote(), profile);
  assert.equal(state.requests, 0);
});

test("publishing replaces an old local preview on the tile and banner", async () => {
  const { service, maintenance, state } = setup(90838392);
  state.preview = { ...profile, serverAddress: "old.example.invalid" };
  await service.retrieveCampus();
  assert.equal(service.currentCampus.preview, true);
  const draft = {
    ...profile,
    serverAddress: "new.example.invalid",
    nextRound: 21,
    announcement: "New notice",
  };
  const result = await maintenance.publishDraft(draft, "revision", "publisher");
  assert.equal(result.status, "updated");
  assert.equal(result.draftSaved, true);
  assert.equal(result.previewCleared, true);
  await state.refresh;
  assert.equal(
    service.currentCampus.profile.serverAddress,
    draft.serverAddress
  );
  assert.equal(service.currentCampus.preview, false);
  assert.equal(service.currentCampus.profile.nextRound, 21);
  assert.equal(service.currentCampus.profile.announcement, draft.announcement);
  assert.equal(state.cached.serverAddress, draft.serverAddress);
  assert.equal(state.saved, draft);
  assert.equal(state.preview, null);
});

test("each publish section preserves the other two, including legacy packs and explicit removal", () => {
  const live = {
    ...profile,
    announcement: "Live",
    serverAddress: "live.example.invalid",
    modpackUrl: "https://example.invalid/live.mrpack",
    modpackVersion: "1",
    client: newCampusClient(),
  };
  const draft = {
    ...profile,
    announcement: "",
    maintenance: false,
    serverName: "New",
    serverAddress: "new.example.invalid",
    currentRound: 20,
    nextRound: 21,
    roundState: "active",
    offlineSince: "2026-01-02T00:00:00Z",
    minecraftVersion: "1.21.1",
    loader: "fabric",
    loaderVersion: "0.16.0",
  };
  assert.deepEqual(campusChanges(live, draft), [
    "announcement",
    "server",
    "pack",
  ]);
  assert.deepEqual(campusChanges(live, structuredClone(live)), []);
  const before = structuredClone([live, draft]);
  for (let mask = 0; mask < 8; mask++) {
    const selected = ["announcement", "server", "pack"].filter(
      (_, i) => mask & (1 << i)
    );
    const result = campusPublication(live, draft, selected);
    assert.deepEqual(campusChanges(live, result.profile), selected);
    for (const field of Object.keys(live)) {
      const included =
        field === "announcement"
          ? mask & 1
          : [
                "serverName",
                "serverAddress",
                "maintenance",
                "currentRound",
                "nextRound",
                "roundState",
                "offlineSince",
              ].includes(field)
            ? mask & 2
            : mask & 4;
      assert.deepEqual(result.profile[field], (included ? draft : live)[field]);
      assert.equal(
        result.fields.includes(field),
        !!included && draft[field] !== live[field]
      );
    }
    assert.equal("client" in result.profile, !(mask & 4));
  }
  assert.deepEqual([live, draft], before);
});

test("file approval follows pinned files and versions, not notice, maintenance or preload", () => {
  const base = {
    ...profile,
    modpackUrl: "https://example.invalid/test.zip",
    modpackVersion: "1",
  };
  const legacy = { ...base, client: { ...newCampusClient(), preload: false } };
  assert.equal(campusPackFiles(legacy), campusPackFiles(base));
  const pinned = {
    ...base,
    client: {
      ...newCampusClient(),
      source: "curseforge",
      projectId: 10,
      fileId: 11,
      extraMods: [
        {
          name: "Extra",
          fileName: "extra.jar",
          sha1: "a".repeat(40),
          url: "https://edge.forgecdn.net/files/11/33/extra.jar",
        },
      ],
    },
  };
  const changed = structuredClone(pinned);
  changed.announcement = "New";
  changed.serverAddress = "new.example.invalid";
  changed.roundState = "ended";
  changed.maintenance = false;
  changed.client.name = "Updated name";
  changed.client.preload = false;
  changed.client.extraMods[0].name = "Updated label";
  assert.equal(campusPackFiles(changed), campusPackFiles(pinned));
  const reordered = Object.fromEntries(Object.entries(pinned.client).reverse());
  assert.deepEqual(campusChanges(pinned, { ...pinned, client: reordered }), []);
  for (const edit of [
    (d) => (d.minecraftVersion = "1.21"),
    (d) => (d.loader = "forge"),
    (d) => (d.loaderVersion = "1"),
    (d) => (d.modpackVersion = "2"),
    (d) => (d.modpackUrl += "?update"),
    (d) => (d.modpackSha256 = "b".repeat(64)),
    (d) => d.client.projectId++,
    (d) => d.client.fileId++,
    (d) => (d.client.source = "modrinth"),
    (d) => d.client.includedMods.push("base.jar"),
    (d) => (d.client.extraMods[0].sha1 = "b".repeat(40)),
    (d) => (d.client.extraMods[0].url += "?update"),
    (d) => (d.client.extraMods[0].fileName = "new.jar"),
    (d) => d.client.extraMods.pop(),
  ]) {
    const next = structuredClone(pinned);
    edit(next);
    assert.notEqual(campusPackFiles(next), campusPackFiles(pinned));
  }
});

test("preload, open, notice and end reuse the online pack while local work stays private", async () => {
  const { service, maintenance, state } = setup(90838392);
  const online = {
    ...profile,
    currentRound: 20,
    nextRound: 21,
    modpackVersion: "1",
    modpackUrl: "https://example.invalid/unavailable.mrpack",
    client: newCampusClient(),
  };
  const staging = {
    ...online,
    modpackVersion: "2",
    modpackUrl: "",
    modpackSha256: "c".repeat(64),
    client: { ...newCampusClient(), source: "local" },
    announcement: "Coming soon",
    serverAddress: "live.example.invalid",
    maintenance: false,
    roundState: "active",
  };
  state.saved = state.preview = staging;
  state.remote = async () => online;
  const publish = async (draft, selected) => {
    const current = await state.remote();
    const update = campusPublication(current, draft, selected).profile;
    const result = await maintenance.publishDraft(
      update,
      "revision",
      "publisher",
      false
    );
    await state.refresh;
    assert.equal(result.draftSaved, false);
    assert.equal(state.saved, staging);
    assert.equal(state.preview, null);
    assert.equal(service.currentCampus.stale, false);
    assert.equal(
      campusPackFiles(service.currentCampus.profile),
      campusPackFiles(online)
    );
    return service.currentCampus.profile;
  };
  const soon = await publish(staging, ["announcement"]);
  assert.equal(soon.serverAddress, "");
  assert.ok(canPreloadCampus(soon));
  const open = await publish(staging, ["server"]);
  assert.equal(open.announcement, "Coming soon");
  const ready = { ended: false, loading: false, candidates: [] };
  assert.equal(campusJoinBlock(open, ready), null);
  const end = await publish(
    {
      ...staging,
      announcement: "Closed",
      roundState: "ended",
      maintenance: true,
    },
    ["announcement", "server"]
  );
  assert.equal(end.announcement, "Closed");
  assert.equal(campusJoinBlock(end, ready), "status.ended");
  assert.equal(canPreloadCampus(end), false);
});

test("a rejected publication keeps the preview and the saved draft intact", async () => {
  const { service, maintenance, state } = setup(90838392);
  const old = { ...profile, announcement: "Private draft" };
  state.saved = state.preview = old;
  await service.retrieveCampus();
  state.publishError = new Error("rejected");
  await assert.rejects(
    maintenance.publishDraft(profile, "revision", "publisher"),
    /rejected/
  );
  assert.equal(state.saved, old);
  assert.equal(state.preview, old);
  assert.equal(service.currentCampus.preview, true);
  assert.equal(state.requests, 0);
});

test("expired checks and legacy relay rejection preserve a Modrinth profile until a mixed update succeeds", async () => {
  const { state, events, maintenance, service } = setup(90838392);
  const mod = {
    name: "A",
    fileName: "a.jar",
    sha1: "a".repeat(40),
    url: "https://cdn.modrinth.com/data/demo/versions/1/a.jar",
  };
  const pure = {
    ...profile,
    modpackUrl: "https://example.invalid/demo.mrpack",
    modpackVersion: "1",
    client: {
      name: "Demo",
      source: "modrinth",
      projectId: null,
      fileId: null,
      preload: true,
      includedMods: ["base.jar"],
      extraMods: [mod],
    },
  };
  const mixed = structuredClone(pure);
  mixed.client.extraMods.push({
    name: "B",
    fileName: "b.jar",
    sha1: "b".repeat(40),
    url: "https://edge.forgecdn.net/files/12/3/b.jar",
  });
  state.remote = async () => pure;
  await service.retrieveCampus();
  const before = structuredClone(state.cached);
  state.saved = state.preview = pure;
  const publish = () => maintenance.publishDraft(mixed, "revision", "owner");
  for (const reason of ["checkRequired", "invalidDraft", "rejected"]) {
    state.publishError = reason;
    await assert.rejects(publish(), (err) => err === reason);
    assert.deepEqual(state.cached, before);
    assert.equal(await state.remote(), pure);
    assert.equal(state.saved, pure);
    assert.equal(state.preview, pure);
    assert.equal(events.length, 1);
  }
  state.publishError = null;
  assert.equal((await publish()).status, "updated");
  await state.refresh;
  assert.deepEqual(state.cached.client, mixed.client);
  assert.equal(state.preview, null);
  assert.equal(state.saved, mixed);
  assert.equal(pure.client.extraMods.length, 1);
  state.remote = async () => {
    throw new Error("offline");
  };
  const fallback = await service.retrieveCampus(true);
  assert.equal(fallback.stale, true);
  assert.deepEqual(structuredClone(fallback.profile.client), mixed.client);
});

test("exiting an existing preview restores the public profile without saving or publishing", async () => {
  const { service, maintenance, state } = setup(90838392);
  const old = { ...profile, announcement: "Local preview" };
  state.saved = state.preview = old;
  state.publishError = new Error("must not publish");
  state.saveError = new Error("must not save");
  await service.retrieveCampus();
  await maintenance.applyPreview(null);
  await state.refresh;
  assert.equal(state.preview, null);
  assert.equal(state.saved, old);
  assert.equal(service.currentCampus.preview, false);
  assert.equal(
    service.currentCampus.profile.announcement,
    profile.announcement
  );
  assert.equal(state.requests, 1);
});

test("an accepted revision is never reported as a failed publish if local storage fails", async () => {
  for (const failure of ["saveError", "clearError"]) {
    const { service, maintenance, state } = setup(90838392);
    state.preview = { ...profile, nextRound: 19 };
    state.result = "unchanged";
    state[failure] = new Error("storage");
    await service.retrieveCampus();
    const result = await maintenance.publishDraft(
      profile,
      "revision",
      "publisher"
    );
    await state.refresh;
    assert.equal(result.status, "unchanged");
    assert.equal(result.draftSaved, failure !== "saveError");
    assert.equal(result.previewCleared, failure !== "clearError");
    assert.equal(service.currentCampus.preview, failure === "clearError");
  }
});

test("an unconfigured relay keeps players on the existing cache", async () => {
  const { service, state } = setup(90838392, "");
  await service.retrieveCampus();
  assert.equal(state.writtenKey, "saumcl.campus.profile");
});

test("campus caches are isolated by the independent GitLab project", async () => {
  for (const id of [0, 123, 456]) {
    const { service, state } = setup(id);
    await service.retrieveCampus();
    const key = id ? `saumcl.campus.profile.${id}` : "saumcl.campus.profile";
    assert.equal(state.writtenKey, key);
    state.remote = async () => {
      throw new Error("offline");
    };
    await service.retrieveCampus(true);
    assert.equal(state.readKey, key);
  }
});

test("banner and server tile share an in-flight configuration request", async () => {
  const { state, events, service } = setup();
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  state.remote = () => gate;
  const banner = service.retrieveCampus();
  const tile = service.retrieveCampus();
  assert.equal(banner, tile);
  release({ ...profile, announcement: "QA notice" });
  await Promise.all([banner, tile]);
  assert.equal(state.requests, 1);
  assert.equal(events.length, 1);
  assert.equal(events[0].detail.announcement, "QA notice");
});

test("a new maintenance preview cannot be overwritten by an older remote response", async () => {
  const { state, events, service } = setup();
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  state.remote = () => gate;
  const old = service.retrieveCampus();
  await new Promise((resolve) => setImmediate(resolve));
  state.preview = { ...profile, announcement: "New preview" };
  await service.retrieveCampus(true);
  release({ ...profile, announcement: "Old public notice" });
  assert.equal((await old).profile.announcement, "New preview");
  assert.equal(state.cached, null);
  assert.equal(events.length, 1);
  assert.equal(events[0].detail.announcement, "New preview");
});

test("a late public response cannot restore an old address or notice in the offline cache", async () => {
  const { state, service } = setup();
  let release;
  state.remote = () =>
    new Promise((resolve) => {
      release = resolve;
    });
  const old = service.retrieveCampus();
  await new Promise((resolve) => setImmediate(resolve));
  state.remote = async () => ({
    ...profile,
    announcement: "Open",
    serverAddress: "new.example.invalid:25566",
  });
  await service.retrieveCampus(true);
  release({ ...profile, announcement: "Old" });
  assert.equal((await old).profile.announcement, "Open");
  state.remote = async () => {
    throw new Error("offline");
  };
  const fallback = await service.retrieveCampus();
  assert.equal(fallback.stale, true);
  assert.equal(fallback.profile.serverAddress, "new.example.invalid:25566");
  assert.equal(fallback.profile.announcement, "Open");
});

test("an explicitly cleared announcement is delivered to hide the banner", async () => {
  const { state, events, service } = setup();
  state.remote = async () => ({ ...profile, announcement: "Existing notice" });
  await service.retrieveCampus();
  state.remote = async () => ({ ...profile, announcement: "" });
  await service.retrieveCampus();
  assert.deepEqual(
    events.map((event) => event.detail.announcement),
    ["Existing notice", ""]
  );
});

test("source failures do not publish a false empty notice and later requests recover", async () => {
  const { state, events, service } = setup();
  state.remote = async () => {
    throw new Error("QA unreachable");
  };
  state.bundled = null;
  await assert.rejects(service.retrieveCampus());
  assert.equal(events.length, 0);
  state.remote = async () => ({ ...profile, announcement: "Recovered notice" });
  await service.retrieveCampus();
  assert.equal(events.length, 1);
  assert.equal(events[0].detail.announcement, "Recovered notice");
});
