import type { CampusClient, CampusDraft } from "@/models/maintenance";

export type CampusSection = "announcement" | "server" | "pack";
type Field = Exclude<keyof CampusDraft, "schemaVersion">;

const sectionOf: Record<Field, CampusSection> = {
  announcement: "announcement",
  serverName: "server",
  serverAddress: "server",
  maintenance: "server",
  currentRound: "server",
  nextRound: "server",
  roundState: "server",
  offlineSince: "server",
  minecraftVersion: "pack",
  loader: "pack",
  loaderVersion: "pack",
  modpackVersion: "pack",
  modpackUrl: "pack",
  modpackSha256: "pack",
  client: "pack",
};

function clientFiles(client?: CampusClient) {
  return [
    client?.source ?? "direct",
    client?.projectId ?? null,
    client?.fileId ?? null,
    client?.includedMods ?? [],
    client?.extraMods.map((mod) => [mod.fileName, mod.url, mod.sha1]) ?? [],
  ];
}

// Match pack_files in maintenance/preflight.rs, including legacy URL-only packs.
export function campusPackFiles(draft: CampusDraft) {
  return JSON.stringify([
    draft.minecraftVersion,
    draft.loader,
    draft.loaderVersion,
    draft.modpackVersion,
    draft.modpackUrl,
    draft.modpackSha256,
    ...clientFiles(draft.client),
  ]);
}

function clientSettings(client?: CampusClient) {
  return (
    client &&
    JSON.stringify([
      ...clientFiles(client),
      client.name,
      client.preload,
      client.extraMods.map((mod) => mod.name),
    ])
  );
}

function changedFields(online: CampusDraft, draft: CampusDraft) {
  return (Object.keys(sectionOf) as Field[]).filter((field) =>
    field === "client"
      ? clientSettings(online.client) !== clientSettings(draft.client)
      : online[field] !== draft[field]
  );
}

export function campusChanges(online: CampusDraft, draft: CampusDraft) {
  return [
    ...new Set(changedFields(online, draft).map((field) => sectionOf[field])),
  ];
}

export function campusPublication(
  online: CampusDraft,
  draft: CampusDraft,
  selected: CampusSection[]
) {
  // Start with the reviewed revision, never the (possibly stale) local copy.
  const profile = { ...online };
  const fields = changedFields(online, draft).filter((field) =>
    selected.includes(sectionOf[field])
  );
  for (const field of fields) {
    if (field === "client" && !draft.client) delete profile.client;
    else Object.assign(profile, { [field]: draft[field] });
  }
  return { profile, fields };
}
