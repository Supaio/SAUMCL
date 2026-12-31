import { invoke } from "@tauri-apps/api/core";
import { InstanceServers, ServerInstance } from "@/models/home-servers";
import { GameServerInfo } from "@/models/instance/misc";
import { CampusDraft } from "@/models/maintenance";
import { InstanceService } from "@/services/instance";
import { MaintenanceService } from "@/services/maintenance";
import { parseCampusProfile } from "@/utils/home-servers";
import publisher from "../../public/campus-publisher.json";

// A new operator must not inherit another project's cached server or download URL.
const CONFIG_CACHE_KEY =
  publisher.projectId && publisher.relayUrl
    ? `saumcl.campus.profile.${publisher.projectId}`
    : "saumcl.campus.profile";
export const CAMPUS_PROFILE_UPDATED_EVENT = "saumcl-campus-profile-updated";

export interface CampusConfigResult {
  profile: CampusDraft;
  preview: boolean;
  stale: boolean;
}

export class HomeServersService {
  private static campusRequest: Promise<CampusConfigResult> | null = null;
  private static latest: CampusConfigResult | null = null;

  static get currentCampus() {
    return this.latest;
  }

  static retrieveCampus(force = false): Promise<CampusConfigResult> {
    if (!force && this.campusRequest) return this.campusRequest;
    if (force) this.latest = null;
    const request: Promise<CampusConfigResult> =
      this.retrieveCampusFromSources()
        .then((result) => {
          // A preview/account switch supersedes both in-flight joins and disk cache writes.
          if (this.campusRequest !== request) {
            if (this.campusRequest) return this.campusRequest;
            if (this.latest) return this.latest;
            throw new Error("CONFIG_CHANGED");
          }
          if (!result.preview && !result.stale) {
            try {
              localStorage.setItem(
                CONFIG_CACHE_KEY,
                JSON.stringify(result.profile)
              );
            } catch {
              // A readable response still works when local storage is unavailable.
            }
          }
          this.latest = result;
          window.dispatchEvent(
            new CustomEvent(CAMPUS_PROFILE_UPDATED_EVENT, {
              detail: result.profile,
            })
          );
          return result;
        })
        .finally(() => {
          if (this.campusRequest === request) this.campusRequest = null;
        });
    this.campusRequest = request;
    return request;
  }

  private static async retrieveCampusFromSources(): Promise<CampusConfigResult> {
    const preview = await MaintenanceService.retrievePreview().catch(
      () => null
    );
    if (preview) return { profile: preview, preview: true, stale: false };
    try {
      const profile = parseCampusProfile(
        await invoke("retrieve_shared_campus_config")
      );
      if (!profile) throw new Error("INVALID_CAMPUS_CONFIG");
      return { profile, preview: false, stale: false };
    } catch {
      if (this.latest && !this.latest.preview) {
        return { ...this.latest, stale: true };
      }
      try {
        const profile = parseCampusProfile(
          JSON.parse(localStorage.getItem(CONFIG_CACHE_KEY) || "null")
        );
        if (profile) return { profile, preview: false, stale: true };
      } catch {
        // Fall back to the bundled profile when no usable cache is available.
      }
    }
    const response = await fetch("/campus-server.json", { cache: "no-store" });
    const profile = parseCampusProfile(await response.json());
    if (!response.ok || !profile) throw new Error("INVALID_CAMPUS_CONFIG");
    return { profile, preview: false, stale: true };
  }

  static async retrieveLocal(instances: ServerInstance[]) {
    const results = await Promise.allSettled(
      instances.map(async (instance): Promise<InstanceServers> => {
        const response = await InstanceService.retrieveGameServerList(
          instance.id,
          false
        );
        if (response.status !== "success")
          throw new Error("SERVER_LIST_FAILED");
        return { instance, servers: response.data };
      })
    );
    const groups = results.flatMap((result) =>
      result.status === "fulfilled" ? [result.value] : []
    );
    return { groups, incomplete: groups.length !== instances.length };
  }

  static queryAddresses(addresses: string[]): Promise<GameServerInfo[]> {
    return invoke("query_game_server_addresses", { addresses });
  }
}
