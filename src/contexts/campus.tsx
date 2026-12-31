import { useRouter } from "next/router";
import {
  type ReactNode,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { useCowDrop } from "@/contexts/cow-drop";
import { useGlobalData } from "@/contexts/global-data";
import { useSharedModals } from "@/contexts/shared-modal";
import type { CampusObservation } from "@/models/home-servers";
import type { GameServerInfo } from "@/models/instance/misc";
import { CampusService } from "@/services/campus";
import {
  CAMPUS_PROFILE_UPDATED_EVENT,
  type CampusConfigResult,
  HomeServersService,
} from "@/services/home-servers";
import { CAMPUS_PREVIEW_CHANGED_EVENT } from "@/services/maintenance";
import {
  campusClientIdentity,
  campusInstanceCandidates,
  campusInstanceKey,
  campusJoinBlock,
  campusRoundEnded,
  canPreloadCampus,
  hasCampusPack,
  normalizeServerAddress,
  observeCampus,
  selectCampusInstance,
} from "@/utils/home-servers";

const OBSERVATION_KEY = "saumcl.campus.observation";
const INSTANCE_KEY = "saumcl.campus.instance";

function useCampusState() {
  const { t } = useTranslation();
  const { pathname } = useRouter();
  const { getInstanceList, getPlayerList, selectedInstance } = useGlobalData();
  const { isGameLaunchBlocked } = useCowDrop();
  const { openSharedModal } = useSharedModals();
  const [campus, setCampus] = useState<CampusConfigResult | null>(null);
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);
  const [joining, setJoining] = useState(false);
  const [joinError, setJoinError] = useState("");
  const [check, setCheck] = useState<{
    ping: GameServerInfo;
    observation: CampusObservation;
    checkedAt: number;
  }>();
  const [pick, setPick] = useState<{ key: string; instanceId: string }>();
  const [installed, setInstalled] = useState<{
    identity: string;
    instanceId: string;
  } | null>(null);
  const lastCheck = useRef(0);
  const joinAttempt = useRef(0);
  const profile = campus?.profile;
  const visible =
    pathname === "/launch" || Boolean(profile?.announcement.trim());
  const instanceList = useMemo(
    () => (visible ? getInstanceList() : undefined),
    [getInstanceList, visible]
  );
  const preload = !!profile && canPreloadCampus(profile);
  const preloadIdentity = preload ? campusClientIdentity(profile) : null;
  const [verifyRevision, setVerifyRevision] = useState(0);
  const readInstalled = useEffectEvent(async () =>
    profile ? CampusService.installed(profile) : null
  );
  const preloaded = Boolean(
    installed &&
    installed.identity === preloadIdentity &&
    instanceList?.some(({ id }) => id === installed.instanceId)
  );

  // Hash additions on a changed client, instance list or manual refresh, not on every notice poll.
  useEffect(() => {
    if (!preloadIdentity || !instanceList?.length) {
      setInstalled(null);
      return;
    }
    let active = true;
    void readInstalled()
      .catch(() => null)
      .then((instanceId) => {
        if (active)
          setInstalled(
            instanceId ? { identity: preloadIdentity, instanceId } : null
          );
      });
    return () => {
      active = false;
    };
  }, [instanceList, preloadIdentity, verifyRevision]);

  // The banner is also available on pages that don't load the selected player.
  const hasEntry =
    visible &&
    !!profile?.serverAddress &&
    !profile.maintenance &&
    profile.roundState !== "ended";
  useEffect(() => {
    if (hasEntry) getPlayerList();
  }, [getPlayerList, hasEntry]);

  const refresh = useCallback(async (force = false) => {
    lastCheck.current = Date.now();
    setPending(true);
    try {
      await HomeServersService.retrieveCampus(force);
    } catch {
      setFailed(true);
    } finally {
      setPending(false);
    }
  }, []);

  // One poll for the whole window. Explicit checks from a join update both views too.
  useEffect(() => {
    const receive = () => {
      setCampus(HomeServersService.currentCampus);
      setFailed(false);
      if (!HomeServersService.currentCampus?.stale) setJoinError("");
    };
    const cancelJoin = () => {
      joinAttempt.current++;
    };
    const invalidate = () => {
      cancelJoin();
      setJoining(false);
      setJoinError("");
      setCampus(null);
      setCheck(undefined);
      void refresh(true);
    };
    const resume = () => {
      if (
        document.visibilityState !== "hidden" &&
        Date.now() - lastCheck.current > 10000
      )
        void refresh();
    };
    const online = () => {
      if (document.visibilityState !== "hidden") void refresh();
    };
    window.addEventListener(CAMPUS_PROFILE_UPDATED_EVENT, receive);
    window.addEventListener(CAMPUS_PREVIEW_CHANGED_EVENT, invalidate);
    window.addEventListener("online", online);
    window.addEventListener("focus", resume);
    document.addEventListener("visibilitychange", resume);
    const timer = setInterval(resume, 60000);
    online();
    return () => {
      cancelJoin();
      clearInterval(timer);
      window.removeEventListener(CAMPUS_PROFILE_UPDATED_EVENT, receive);
      window.removeEventListener(CAMPUS_PREVIEW_CHANGED_EVENT, invalidate);
      window.removeEventListener("online", online);
      window.removeEventListener("focus", resume);
      document.removeEventListener("visibilitychange", resume);
    };
  }, [refresh]);

  useEffect(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(INSTANCE_KEY) || "null");
      if (
        typeof saved?.key === "string" &&
        typeof saved.instanceId === "string"
      )
        setPick(saved);
    } catch {
      // Local choices remain usable without persistent storage.
    }
  }, [instanceList]);

  // A slow or unreachable server in a player's own list must not hold up campus status.
  useEffect(() => {
    if (!visible || !campus || !profile?.serverAddress) return;
    let active = true;
    let previous: CampusObservation | null = null;
    try {
      if (!campus.preview)
        previous = JSON.parse(localStorage.getItem(OBSERVATION_KEY) || "null");
    } catch {
      // No usable observation yet.
    }
    void HomeServersService.queryAddresses([profile.serverAddress])
      .then(([next]) => {
        if (!active || !next?.isQueried) return;
        const checkedAt = Date.now();
        const observed = observeCampus(
          profile,
          previous,
          next.online,
          checkedAt
        );
        setCheck({ ping: next, observation: observed, checkedAt });
        if (!campus.preview) {
          try {
            localStorage.setItem(OBSERVATION_KEY, JSON.stringify(observed));
          } catch {
            // The in-memory observation still applies to this check.
          }
        }
      })
      .catch(() => {
        if (active) setFailed(true);
      });
    return () => {
      active = false;
    };
  }, [campus, profile, visible]);

  const currentPing =
    check &&
    profile &&
    normalizeServerAddress(check.ping.ip) ===
      normalizeServerAddress(profile.serverAddress)
      ? check.ping
      : undefined;
  const ended = Boolean(
    profile &&
    !preload &&
    campusRoundEnded(
      profile,
      currentPing?.online,
      check?.observation ?? null,
      check?.checkedAt ?? 0
    )
  );
  const candidates = profile
    ? campusInstanceCandidates(profile, instanceList ?? [])
    : [];
  const current = selectCampusInstance(
    candidates,
    profile && pick?.key === campusInstanceKey(profile)
      ? pick.instanceId
      : undefined,
    selectedInstance?.id
  );
  const select = (instanceId: string, target = profile) => {
    if (!target) return;
    const choice = { key: campusInstanceKey(target), instanceId };
    setPick(choice);
    try {
      localStorage.setItem(INSTANCE_KEY, JSON.stringify(choice));
    } catch {
      // Keep the selection for this session.
    }
  };
  const selection = { ended, loading: !instanceList, current, candidates };
  const block = profile ? campusJoinBlock(profile, selection) : "loading";
  const disabled = Boolean(
    joining ||
    (preload ? preloaded || !instanceList : block || isGameLaunchBlocked)
  );
  const cachedJoin = Boolean(campus?.stale && current && !block);
  const label = t(
    preload
      ? preloaded
        ? "HomeServersCard.preloaded"
        : "HomeServersCard.preload"
      : cachedJoin
        ? "HomeServersCard.joinCached"
        : "LaunchPage.button.joinCampusServer"
  );
  const hint = preload
    ? preloaded
      ? label
      : t("CampusClientModal.preloadDescription")
    : isGameLaunchBlocked
      ? t("CowDropGame.launchBlocked")
      : cachedJoin
        ? t("HomeServersCard.cachedHint")
        : t(
            `HomeServersCard.${block ?? (hasCampusPack(profile) ? "autoPrepare" : "join")}`
          );

  const join = async () => {
    if (!campus || !profile || disabled) return;
    const attempt = ++joinAttempt.current;
    setJoining(true);
    setJoinError("");
    try {
      const latest = await HomeServersService.retrieveCampus();
      if (attempt !== joinAttempt.current) return;
      if (
        latest.stale &&
        (!cachedJoin ||
          campusInstanceKey(latest.profile) !== campusInstanceKey(profile))
      ) {
        setJoinError("syncFailed");
        return;
      }
      const next = latest.profile;
      if (
        latest.preview !== campus.preview ||
        campusClientIdentity(next) !== campusClientIdentity(profile)
      ) {
        setJoinError("clientChanged");
        return;
      }
      // Keep the action the player clicked even if the server opened during the check.
      if (preload) {
        if (!canPreloadCampus(next)) {
          setJoinError("clientChanged");
          return;
        }
        openSharedModal("campus-client", { preloadOnly: true });
        return;
      }
      if (campusJoinBlock(next, selection)) return;
      if (hasCampusPack(next)) {
        openSharedModal("campus-client", { preferredInstanceId: current?.id });
      } else if (current) {
        select(current.id, next);
        openSharedModal("launch", {
          instanceId: current.id,
          quickPlayMultiplayer: next.serverAddress,
        });
      }
    } catch {
      if (attempt === joinAttempt.current) setJoinError("syncFailed");
    } finally {
      if (attempt === joinAttempt.current) setJoining(false);
    }
  };

  return {
    profile,
    preview: campus?.preview,
    stale: campus?.stale,
    pending,
    failed,
    refresh: () => {
      setVerifyRevision((value) => value + 1);
      return refresh();
    },
    ping: currentPing,
    ended,
    candidates,
    current,
    select,
    instanceList,
    preload,
    preloaded,
    disabled,
    label,
    hint,
    joining,
    join,
    joinError,
  };
}

const CampusContext = createContext<ReturnType<typeof useCampusState> | null>(
  null
);

export function CampusProvider({ children }: { children: ReactNode }) {
  const value = useCampusState();
  return (
    <CampusContext.Provider value={value}>{children}</CampusContext.Provider>
  );
}

export function useCampus() {
  const value = useContext(CampusContext);
  if (!value) throw new Error("Missing CampusProvider");
  return value;
}
