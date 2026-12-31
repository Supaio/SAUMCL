import type {
  CampusObservation,
  HomeServer,
  InstanceServers,
} from "@/models/home-servers";
import type { InstanceSummary } from "@/models/instance/misc";
import type {
  CampusClient,
  CampusDraft,
  CampusMod,
} from "@/models/maintenance";

export function newCampusClient(): CampusClient {
  return {
    source: "direct",
    name: "",
    projectId: null,
    fileId: null,
    preload: true,
    includedMods: [],
    extraMods: [],
  };
}

export function hasCampusPack(profile?: CampusDraft): boolean {
  return (
    !!profile?.modpackUrl.trim() ||
    (profile?.client?.source === "local" && !!profile.modpackSha256)
  );
}

export function hasLocalFiles(profile: CampusDraft): boolean {
  return (
    profile.client?.source === "local" ||
    !!profile.client?.extraMods.some((mod) => !mod.url)
  );
}

export function campusModSource(value: string, fileName: string) {
  if (!/^(?![. ])[^\u0000-\u001f\u007f\\/:<>"|?*]+\.jar$/i.test(fileName))
    return null;
  try {
    const url = new URL(value);
    if (url.protocol !== "https:" || url.username || url.password || url.port)
      return null;
    if (
      url.hostname === "cdn.modrinth.com" &&
      /^\/data\/.*\.jar$/i.test(url.pathname)
    )
      return "Modrinth";
    const file = /^\/files\/\d+\/\d{1,3}\/([^/]+)$/.exec(url.pathname);
    if (
      /^(edge|mediafilez|media)\.forgecdn\.net$/.test(url.hostname) &&
      !url.search &&
      !url.hash &&
      file &&
      decodeURIComponent(file[1]) === fileName
    )
      return "CurseForge";
  } catch {
    return null;
  }
  return null;
}

export function campusModConflict(client: CampusClient, item: CampusMod) {
  const file = item.fileName.toLowerCase();
  if (client.includedMods.some((name) => name.toLowerCase() === file))
    return "inPack";
  if (
    client.extraMods.some(
      (mod) =>
        mod.fileName.toLowerCase() === file ||
        mod.sha1.toLowerCase() === item.sha1.toLowerCase() ||
        mod.name.toLowerCase() === item.name.toLowerCase()
    )
  )
    return "duplicate";
  return null;
}

function extraIdentity(profile: CampusDraft) {
  return (profile.client?.extraMods ?? [])
    .map((mod) => JSON.stringify([mod.fileName, mod.sha1.toLowerCase()]))
    .sort();
}

export const CAMPUS_OFFLINE_END_MS = 48 * 60 * 60 * 1000;
export const normalizeServerAddress = (address: string) =>
  address.trim().toLowerCase();

export function campusInstanceKey(profile: CampusDraft): string {
  return JSON.stringify([
    normalizeServerAddress(profile.serverAddress),
    profile.currentRound,
    profile.minecraftVersion.trim(),
    profile.loader,
    profile.loaderVersion.trim(),
    profile.modpackVersion.trim(),
    profile.modpackSha256?.toLowerCase() ?? "",
    profile.modpackUrl.trim(),
    ...extraIdentity(profile),
  ]);
}

export function campusInstanceCandidates(
  profile: CampusDraft,
  instances: InstanceSummary[]
): InstanceSummary[] {
  const loaders: Record<CampusDraft["loader"], string[]> = {
    none: ["Unknown"],
    fabric: ["Fabric"],
    forge: ["Forge", "LegacyForge", "Cleanroom"],
    neoforge: ["NeoForge"],
    quilt: ["Quilt"],
  };
  const version = profile.minecraftVersion.trim();
  const loaderVersion = profile.loaderVersion.trim();
  const modpackVersion = profile.modpackVersion.trim();
  return instances.filter(
    (instance) =>
      instance.modLoader.status === "Installed" &&
      (!version || instance.version === version) &&
      loaders[profile.loader].includes(instance.modLoader.loaderType) &&
      (profile.loader === "none" ||
        !loaderVersion ||
        instance.modLoader.version === loaderVersion) &&
      (!modpackVersion || instance.modpackVersion === modpackVersion)
  );
}

export function selectCampusInstance(
  candidates: InstanceSummary[],
  savedId?: string,
  selectedId?: string
): InstanceSummary | undefined {
  return (
    candidates.find(({ id }) => id === savedId) ||
    candidates.find(({ id }) => id === selectedId) ||
    (candidates.length === 1 ? candidates[0] : undefined)
  );
}

export function canPreloadCampus(profile: CampusDraft): boolean {
  return (
    profile.maintenance &&
    profile.roundState !== "ended" &&
    profile.client?.preload !== false &&
    hasCampusPack(profile) &&
    !!profile.modpackVersion.trim()
  );
}

export function campusJoinBlock(
  profile: CampusDraft,
  {
    ended,
    loading,
    current,
    candidates,
  }: {
    ended: boolean;
    loading: boolean;
    current?: InstanceSummary;
    candidates: InstanceSummary[];
  }
): string | null {
  if (ended || profile.roundState === "ended") return "status.ended";
  if (profile.maintenance) return "maintenance";
  if (!profile.serverAddress.trim()) return "addressPending";
  if (loading) return "loading";
  if (hasCampusPack(profile))
    return profile.modpackVersion.trim() ? null : "packVersionRequired";
  if (current) return null;
  return candidates.length ? "chooseCampusInstance" : "noCampusInstance";
}

export function parseCampusProfile(value: unknown): CampusDraft | null {
  if (!value || typeof value !== "object") return null;
  const input = value as Record<string, unknown>;
  const fields = [
    "serverName",
    "serverAddress",
    "minecraftVersion",
    "loaderVersion",
    "modpackVersion",
    "modpackUrl",
    "announcement",
  ] as const;
  if (
    input.schemaVersion !== 1 ||
    typeof input.maintenance !== "boolean" ||
    !fields.every((field) => typeof input[field] === "string") ||
    /\s|:\/\//.test(String(input.serverAddress)) ||
    !["none", "fabric", "forge", "neoforge", "quilt"].includes(
      String(input.loader)
    )
  ) {
    return null;
  }
  const roundValid = (round: unknown) =>
    round === null ||
    (Number.isInteger(round) && Number(round) > 0 && Number(round) <= 9999);
  const currentRound = input.currentRound ?? null;
  const nextRound = input.nextRound === undefined ? 20 : input.nextRound;
  const roundState = input.roundState ?? "auto";
  const offlineSince = input.offlineSince ?? null;
  const modpackSha256 = input.modpackSha256 ?? "";
  const client = input.client as CampusClient | undefined;
  if (
    client !== undefined &&
    (!client ||
      !["curseforge", "modrinth", "direct"].includes(client.source) ||
      typeof client.name !== "string" ||
      typeof client.preload !== "boolean" ||
      !Array.isArray(client.includedMods) ||
      !client.includedMods.every((name) => typeof name === "string") ||
      !Array.isArray(client.extraMods) ||
      !client.extraMods.every(
        (mod) =>
          mod &&
          typeof mod.name === "string" &&
          typeof mod.fileName === "string" &&
          typeof mod.url === "string" &&
          campusModSource(mod.url, mod.fileName) !== null &&
          typeof mod.sha1 === "string" &&
          /^[a-f\d]{40}$/i.test(mod.sha1)
      ))
  )
    return null;
  if (
    !roundValid(currentRound) ||
    !roundValid(nextRound) ||
    !["auto", "active", "ended"].includes(String(roundState)) ||
    typeof modpackSha256 !== "string" ||
    (modpackSha256 !== "" && !/^[a-f\d]{64}$/i.test(modpackSha256)) ||
    (offlineSince !== null &&
      (typeof offlineSince !== "string" ||
        !Number.isFinite(Date.parse(offlineSince))))
  ) {
    return null;
  }
  return {
    ...Object.fromEntries(fields.map((field) => [field, input[field]])),
    schemaVersion: 1,
    loader: input.loader,
    maintenance: input.maintenance,
    currentRound,
    nextRound,
    roundState,
    offlineSince,
    modpackSha256,
    ...(client && { client }),
  } as CampusDraft;
}

export function campusClientIdentity(profile: CampusDraft): string {
  const hash = profile.modpackSha256?.toLowerCase() ?? "";
  return JSON.stringify([
    profile.currentRound,
    profile.minecraftVersion.trim(),
    profile.loader,
    profile.loaderVersion.trim(),
    profile.modpackVersion.trim(),
    hash ? "" : profile.modpackUrl.trim(),
    hash,
    ...extraIdentity(profile),
  ]);
}

export function buildHomeServers(
  campus: CampusDraft,
  groups: InstanceServers[]
): HomeServer[] {
  const pinned: HomeServer = {
    id: "campus",
    name: campus.serverName,
    address: campus.serverAddress.trim(),
    iconSrc: "",
    campus: true,
    instances: [],
  };
  const rows: HomeServer[] = [pinned];
  const byAddress = new Map<string, HomeServer>();
  if (pinned.address) {
    byAddress.set(normalizeServerAddress(pinned.address), pinned);
  }
  for (const { instance, servers } of groups) {
    for (const server of servers) {
      const address = server.ip.trim();
      if (!address) continue;
      const key = normalizeServerAddress(address);
      let row = byAddress.get(key);
      if (!row) {
        row = {
          id: key,
          name: server.name || address,
          address,
          iconSrc: server.iconSrc,
          campus: false,
          instances: [],
        };
        rows.push(row);
        byAddress.set(key, row);
      }
      if (!row.instances.some(({ id }) => id === instance.id)) {
        row.instances.push(instance);
      }
    }
  }
  return rows;
}

export function observeCampus(
  profile: CampusDraft,
  previous: CampusObservation | null,
  online: boolean,
  now: number
): CampusObservation {
  const key = `${normalizeServerAddress(profile.serverAddress)}|${profile.currentRound ?? ""}|${profile.nextRound ?? ""}`;
  const validTime = (value: unknown): value is number =>
    typeof value === "number" &&
    Number.isFinite(value) &&
    value >= 0 &&
    value <= now;
  const history = previous?.key === key ? previous : null;
  const lastOnlineAt = validTime(history?.lastOnlineAt)
    ? history.lastOnlineAt
    : null;
  if (online) return { key, firstOfflineAt: null, lastOnlineAt: now };
  const publishedSince = profile.offlineSince
    ? Date.parse(profile.offlineSince)
    : Number.NaN;
  const sharedSince =
    validTime(publishedSince) &&
    (lastOnlineAt === null || publishedSince > lastOnlineAt)
      ? publishedSince
      : null;
  const localSince = validTime(history?.firstOfflineAt)
    ? history.firstOfflineAt
    : now;
  return { key, firstOfflineAt: sharedSince ?? localSince, lastOnlineAt };
}

export function campusRoundEnded(
  profile: CampusDraft,
  online: boolean | undefined,
  observation: CampusObservation | null,
  now: number
): boolean {
  if (profile.roundState === "ended") return true;
  if (
    profile.roundState !== "auto" ||
    !profile.serverAddress.trim() ||
    online !== false ||
    observation?.firstOfflineAt == null
  ) {
    return false;
  }
  const key = `${normalizeServerAddress(profile.serverAddress)}|${profile.currentRound ?? ""}|${profile.nextRound ?? ""}`;
  return (
    observation.key === key &&
    now - observation.firstOfflineAt > CAMPUS_OFFLINE_END_MS
  );
}
