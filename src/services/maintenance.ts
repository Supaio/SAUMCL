import { Channel, invoke } from "@tauri-apps/api/core";
import { ModpackMetaInfo } from "@/models/instance/misc";
import {
  CampusCheckProgress,
  CampusCheckReport,
  CampusDraft,
  CampusMod,
  CampusPublishStatus,
  CampusPublisherStatus,
  HostingPreviewReport,
  HostingPreviewStep,
  MaintainerIdentity,
  MaintenanceStatus,
  PublishedCampusDraft,
} from "@/models/maintenance";
import { COMMUNITY_CHANGED_EVENT } from "@/services/community";

export const CAMPUS_PREVIEW_CHANGED_EVENT = "saumcl-campus-preview-changed";

// Handle errors in the page without logging authorization input or file contents.
export class MaintenanceService {
  static inspectModpack(input: {
    path?: string;
    downloadUrl?: string;
    expectedSha1?: string;
    projectId?: number;
    fileId?: number;
  }): Promise<{
    sha256: string;
    includedMods: string[];
    metadata: ModpackMetaInfo;
  }> {
    return invoke("inspect_campus_modpack", input);
  }

  static inspectMod(path: string): Promise<CampusMod> {
    return invoke("inspect_campus_mod", { path });
  }

  static checkDraft(
    draft: CampusDraft,
    onProgress: (progress: CampusCheckProgress) => void
  ): Promise<CampusCheckReport> {
    const progress = new Channel<CampusCheckProgress>();
    progress.onmessage = onProgress;
    return invoke("check_campus_draft", { draft, progress });
  }

  static cancelCheck(): Promise<void> {
    return invoke("cancel_campus_check");
  }

  static previewHosting(
    draft: CampusDraft,
    step: HostingPreviewStep
  ): Promise<HostingPreviewReport> {
    return invoke("preview_campus_hosting", { draft, step });
  }

  static retrieveStatus(): Promise<MaintenanceStatus> {
    return invoke("retrieve_maintenance_status");
  }

  static async activateKey(key: string): Promise<MaintainerIdentity> {
    const identity = await invoke<MaintainerIdentity>(
      "activate_maintenance_key",
      { key }
    );
    this.notifyAuthorizationChanged();
    return identity;
  }

  static async importKey(path: string): Promise<MaintainerIdentity> {
    const identity = await invoke<MaintainerIdentity>(
      "import_maintenance_key",
      { path }
    );
    this.notifyAuthorizationChanged();
    return identity;
  }

  static async deactivate(): Promise<void> {
    await invoke("deactivate_maintenance_mode");
    this.notifyAuthorizationChanged();
  }

  static notifyAuthorizationChanged(): void {
    window.dispatchEvent(new Event(CAMPUS_PREVIEW_CHANGED_EVENT));
    window.dispatchEvent(new Event(COMMUNITY_CHANGED_EVENT));
  }

  static retrieveDraft(): Promise<CampusDraft> {
    return invoke("retrieve_campus_draft");
  }

  static saveDraft(draft: CampusDraft): Promise<void> {
    return invoke("save_campus_draft", { draft });
  }

  static retrievePublisher(): Promise<CampusPublisherStatus> {
    return invoke("retrieve_campus_publisher");
  }

  static retrievePublishedDraft(): Promise<PublishedCampusDraft> {
    return invoke("retrieve_published_campus_draft");
  }

  static retrievePreviousDraft(): Promise<PublishedCampusDraft | null> {
    return invoke("retrieve_previous_campus_draft");
  }

  static async publishDraft(
    draft: CampusDraft,
    revision: string,
    publisherId: string,
    saveLocalDraft = true
  ) {
    const status = await invoke<CampusPublishStatus>("publish_campus_draft", {
      draft,
      revision,
      publisherId,
    });
    // The server has already accepted this revision. A local failure must
    // never prompt the maintainer to submit it again.
    const [save, clear] = await Promise.allSettled([
      // A partial publication contains online values for the other sections.
      // Never replace the maintainer's own work with that merged copy.
      saveLocalDraft ? this.saveDraft(draft) : undefined,
      this.applyPreview(null),
    ]);
    return {
      status,
      draftSaved: saveLocalDraft && save.status === "fulfilled",
      previewCleared: clear.status === "fulfilled",
    };
  }

  static async applyPreview(draft: CampusDraft | null): Promise<void> {
    await invoke("apply_campus_preview", { draft });
    window.dispatchEvent(new Event(CAMPUS_PREVIEW_CHANGED_EVENT));
  }

  static retrievePreview(): Promise<CampusDraft | null> {
    return invoke("retrieve_campus_preview");
  }
}
