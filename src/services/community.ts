import { invoke } from "@tauri-apps/api/core";
import { fetch as nativeFetch } from "@tauri-apps/plugin-http";
import {
  CommunityDraft,
  CommunityFeed,
  PublishedRewards,
} from "@/models/community";
import { parseCommunityFeed } from "@/utils/community";

// Only reviewed public content is published to this shared static file.
const COMMUNITY_FEED_URLS = [
  "https://gitlab.com/api/v4/projects/90838392/repository/files/public%2Fcommunity.json/raw?ref=main",
  "https://raw.githubusercontent.com/Supaio/SAUMCL/main/public/community.json",
  "https://gitlab.com/Supaio/saumcl/-/raw/main/public/community.json",
];
const CACHE_KEY = "saumcl.community.feed";
const PUBLISHED_CACHE_KEY = "saumcl.community.published";
export const COMMUNITY_CHANGED_EVENT = "saumcl-community-changed";

function cachedFeed(key: string): CommunityFeed | null {
  try {
    return parseCommunityFeed(JSON.parse(localStorage.getItem(key) || "null"));
  } catch {
    return null;
  }
}

export class CommunityService {
  static retrieveDraft(): Promise<CommunityDraft> {
    return invoke("retrieve_community_draft");
  }

  static saveDraft(draft: CommunityDraft): Promise<void> {
    return invoke("save_community_draft", { draft });
  }

  static exportFeed(draft: CommunityDraft, path: string): Promise<void> {
    return invoke("export_community_feed", { draft, path });
  }

  static retrievePublishedRewards(): Promise<PublishedRewards> {
    return invoke("retrieve_published_rewards");
  }

  static async publishReward(
    id: string,
    revision: string,
    withdraw: boolean
  ): Promise<"updated" | "unchanged"> {
    const status = await invoke<"updated" | "unchanged">(
      "publish_community_reward",
      { id, revision, withdraw }
    );
    window.dispatchEvent(new Event(COMMUNITY_CHANGED_EVENT));
    return status;
  }

  static async applyPreview(draft: CommunityDraft | null): Promise<void> {
    await invoke("apply_community_preview", { draft });
    window.dispatchEvent(new Event(COMMUNITY_CHANGED_EVENT));
  }

  static async retrieveFeed(): Promise<{
    feed: CommunityFeed;
    preview: boolean;
    stale: boolean;
  }> {
    const preview = parseCommunityFeed(
      await invoke("retrieve_community_preview").catch(() => null)
    );
    if (preview) return { feed: preview, preview: true, stale: false };
    for (const [index, endpoint] of COMMUNITY_FEED_URLS.entries()) {
      const primary = index === 0;
      try {
        const response = await nativeFetch(endpoint, {
          headers: { "User-Agent": "SAUMCL", "Cache-Control": "no-cache" },
          connectTimeout: 10000,
        });
        if (!response.ok) throw new Error("COMMUNITY_FETCH_FAILED");
        const feed = parseCommunityFeed(await response.json());
        if (!feed) throw new Error("INVALID_COMMUNITY_FEED");
        try {
          localStorage.setItem(
            primary ? PUBLISHED_CACHE_KEY : CACHE_KEY,
            JSON.stringify(feed)
          );
        } catch {
          /* Use the response without caching. */
        }
        return { feed, preview: false, stale: false };
      } catch {
        if (primary) {
          // Keep the latest published list during an outage, including withdrawals.
          const feed = cachedFeed(PUBLISHED_CACHE_KEY);
          if (feed) return { feed, preview: false, stale: true };
        }
      }
    }
    const cached = cachedFeed(CACHE_KEY);
    if (cached) return { feed: cached, preview: false, stale: true };
    const response = await fetch("/community.json", { cache: "no-store" });
    const feed = parseCommunityFeed(await response.json());
    if (!response.ok || !feed) throw new Error("INVALID_COMMUNITY_FEED");
    return { feed, preview: false, stale: true };
  }
}
