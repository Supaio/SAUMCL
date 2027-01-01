export interface MaintainerIdentity {
  id: string;
  name: string;
  accountUuid: string;
}

export interface MaintenanceStatus {
  configured: boolean;
  accountUuid: string | null;
  identity: MaintainerIdentity | null;
  invalidSavedKey: boolean;
}

export interface CampusPublisherStatus {
  projectId: number | null;
  configUrl: string;
  publisherId: string;
}

export interface PublishedCampusDraft {
  revision: string;
  profile: CampusDraft;
}

export type CampusPublishStatus = "updated" | "unchanged";

export interface CampusCheckProgress {
  checked: number;
  total: number;
}

export interface CampusCheckReport {
  checked: number;
  issues: { name: string; reason: string }[];
}

export type HostingPreviewStep = "check" | "upload" | "download";

export interface HostingPreviewReport {
  step: HostingPreviewStep;
  bytes: number;
  configId: string;
  externalFiles: number;
  installation?: {
    bundledFiles: number;
    addedMods: number;
    pendingFiles: number;
  };
  files: {
    name: string;
    bytes: number;
    digest: string;
    pack: boolean;
    reused: boolean;
  }[];
}

export interface CampusMod {
  name: string;
  fileName: string;
  url: string;
  sha1: string;
}

export interface CampusClient {
  source: "curseforge" | "modrinth" | "local" | "direct";
  name: string;
  projectId: number | null;
  fileId: number | null;
  preload: boolean;
  includedMods: string[];
  extraMods: CampusMod[];
}

export interface CampusDraft {
  schemaVersion: number;
  serverName: string;
  serverAddress: string;
  minecraftVersion: string;
  loader: "none" | "fabric" | "forge" | "neoforge" | "quilt";
  loaderVersion: string;
  modpackVersion: string;
  modpackUrl: string;
  modpackSha256: string;
  client?: CampusClient;
  announcement: string;
  maintenance: boolean;
  currentRound: number | null;
  nextRound: number | null;
  roundState: "auto" | "active" | "ended";
  offlineSince: string | null;
}
