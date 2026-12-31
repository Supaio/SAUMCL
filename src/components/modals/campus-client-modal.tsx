import {
  Alert,
  AlertIcon,
  Box,
  Button,
  HStack,
  Modal,
  ModalBody,
  ModalCloseButton,
  ModalContent,
  ModalFooter,
  ModalHeader,
  ModalOverlay,
  ModalProps,
  Progress,
  Text,
  VStack,
} from "@chakra-ui/react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { CampusPackSummary } from "@/components/campus-mod-list";
import { useLauncherConfig } from "@/contexts/config";
import { useCowDrop } from "@/contexts/cow-drop";
import { useGlobalDataDispatch } from "@/contexts/global-data";
import { useSharedModals } from "@/contexts/shared-modal";
import { CampusDraft } from "@/models/maintenance";
import { CampusInstallStatus, CampusService } from "@/services/campus";
import {
  type CampusConfigResult,
  HomeServersService,
} from "@/services/home-servers";
import { InstanceService } from "@/services/instance";
import {
  campusClientIdentity,
  campusInstanceKey,
  canPreloadCampus,
  hasCampusPack,
} from "@/utils/home-servers";

interface CampusClientModalProps extends Omit<ModalProps, "children"> {
  preferredInstanceId?: string;
  preloadOnly?: boolean;
}

const CampusClientModal = ({
  preferredInstanceId,
  preloadOnly = false,
  ...props
}: CampusClientModalProps) => {
  const { t } = useTranslation();
  const { config, getJavaInfos } = useLauncherConfig();
  const { canLaunchGame } = useCowDrop();
  const { setInstanceList } = useGlobalDataDispatch();
  const { openSharedModal } = useSharedModals();
  const [requestId, setRequestId] = useState(() => crypto.randomUUID());
  const [profile, setProfile] = useState<CampusDraft | null>(null);
  const [progress, setProgress] = useState<CampusInstallStatus | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(true);
  const [ready, setReady] = useState<{
    id: string;
    config: CampusConfigResult;
  } | null>(null);
  const initialConfig = useRef(HomeServersService.currentCampus);
  const currentRequest = useRef(requestId);
  currentRequest.current = requestId;
  const started = useRef("");
  const preparing = useRef("");
  const closed = useRef(false);
  const canLaunchRef = useRef(canLaunchGame);
  canLaunchRef.current = canLaunchGame;

  useEffect(() => {
    closed.current = false;
    return () => {
      closed.current = true;
      const operation = preparing.current;
      // Strict Mode replays effects without actually closing the modal.
      queueMicrotask(() => {
        if (closed.current && operation)
          void CampusService.cancel(operation).catch(() => {});
      });
    };
  }, []);

  useEffect(() => {
    if (!busy || ready) return;
    const poll = async () => {
      try {
        const next = await CampusService.status();
        if (
          !closed.current &&
          currentRequest.current === requestId &&
          next.requestId === requestId
        )
          setProgress(next);
      } catch {
        // The preparation command remains authoritative if a progress poll fails.
      }
    };
    const timer = setInterval(() => void poll(), 500);
    void poll();
    return () => clearInterval(timer);
  }, [requestId, busy, ready]);

  const handleClose = useCallback(() => {
    closed.current = true;
    props.onClose();
  }, [props]);

  const finishPreparation = useCallback(
    async (id: string, prepared: CampusConfigResult, operation: string) => {
      const latest = prepared.stale
        ? HomeServersService.currentCampus
        : await HomeServersService.retrieveCampus().catch(() => null);
      if (closed.current || currentRequest.current !== operation) return;
      if (
        !latest ||
        (latest.stale &&
          (!prepared.stale ||
            campusInstanceKey(latest.profile) !==
              campusInstanceKey(prepared.profile)))
      )
        throw "SYNC_FAILED";
      if (
        prepared.preview !== latest.preview ||
        campusClientIdentity(latest.profile) !==
          campusClientIdentity(prepared.profile)
      )
        throw "CONFIG_CHANGED";
      if (
        latest.profile.roundState === "ended" ||
        (!preloadOnly &&
          (!latest.profile.serverAddress || latest.profile.maintenance))
      )
        throw "CAMPUS_UNAVAILABLE";
      if (!preloadOnly && !canLaunchRef.current()) throw "COW_BLOCKED";
      const instances = await InstanceService.retrieveInstanceList();
      if (closed.current || currentRequest.current !== operation) return;
      if (
        instances.status !== "success" ||
        !instances.data.some((instance) => instance.id === id)
      )
        throw "INSTANCE_NOT_READY";
      setInstanceList(instances.data);
      getJavaInfos(true);
      try {
        localStorage.setItem(
          "saumcl.campus.instance",
          JSON.stringify({
            key: campusInstanceKey(latest.profile),
            instanceId: id,
          })
        );
      } catch {
        // The installed receipt still allows discovery after restarting.
      }
      // A pre-download never authorizes launching, even if maintenance just ended.
      if (preloadOnly) return;
      props.onClose();
      openSharedModal("launch", {
        instanceId: id,
        quickPlayMultiplayer: latest.profile.serverAddress,
      });
    },
    [getJavaInfos, openSharedModal, preloadOnly, props, setInstanceList]
  );

  useEffect(() => {
    if (started.current === requestId) return;
    started.current = requestId;
    closed.current = false;
    setBusy(true);
    setError("");
    setReady(null);
    setProgress(null);
    const run = async () => {
      try {
        // The join button has already fetched the latest profile. Only retries need another read.
        const initial = initialConfig.current;
        initialConfig.current = null;
        const next =
          initial ??
          (await HomeServersService.retrieveCampus().catch(() => null));
        if (closed.current || currentRequest.current !== requestId) return;
        if (!next || (next.stale && (preloadOnly || !initial?.stale)))
          throw "SYNC_FAILED";
        if (preloadOnly && !canPreloadCampus(next.profile))
          throw "CONFIG_CHANGED";
        if (!hasCampusPack(next.profile)) throw "CONFIG_CHANGED";
        setProfile(next.profile);
        preparing.current = requestId;
        const id = await CampusService.prepare(
          next.profile,
          requestId,
          preferredInstanceId,
          next.stale,
          preloadOnly
        );
        preparing.current = "";
        if (closed.current || currentRequest.current !== requestId) return;
        setReady({ id, config: next });
        await finishPreparation(id, next, requestId);
      } catch (failure) {
        if (!closed.current && currentRequest.current === requestId)
          setError(String(failure));
      } finally {
        if (preparing.current === requestId) preparing.current = "";
        if (!closed.current && currentRequest.current === requestId)
          setBusy(false);
      }
    };
    void run();
  }, [finishPreparation, preferredInstanceId, preloadOnly, requestId]);

  const handleRetry = () => {
    setRequestId(crypto.randomUUID());
  };
  const handleContinue = async () => {
    if (!ready) return;
    setBusy(true);
    setError("");
    try {
      await finishPreparation(ready.id, ready.config, currentRequest.current);
    } catch (failure) {
      if (!closed.current) setError(String(failure));
    } finally {
      if (!closed.current) setBusy(false);
    }
  };
  const phase = error
    ? "failed"
    : ready
      ? "complete"
      : progress?.phase || "preparing";
  const canContinue =
    ready &&
    ["COW_BLOCKED", "SYNC_FAILED", "CAMPUS_UNAVAILABLE"].includes(error);
  const percent = ready
    ? 100
    : progress?.total
      ? Math.min(100, (progress.current * 100) / progress.total)
      : undefined;
  const size = (bytes: number) => `${(bytes / 1024 / 1024).toFixed(1)} MiB`;

  return (
    <Modal
      {...props}
      onClose={handleClose}
      closeOnOverlayClick={false}
      size="lg"
    >
      <ModalOverlay />
      <ModalContent id="campus-client-modal">
        <ModalHeader>
          {t(
            preloadOnly ? "HomeServersCard.preload" : "CampusClientModal.title"
          )}
        </ModalHeader>
        <ModalCloseButton />
        <ModalBody>
          <VStack align="stretch" spacing={4}>
            {profile && (
              <Box>
                <Text fontWeight="semibold">{profile.serverName}</Text>
                {profile.client ? (
                  <CampusPackSummary profile={profile} />
                ) : (
                  <Text fontSize="sm" className="secondary-text">
                    {t("CampusClientModal.version", {
                      version:
                        profile.modpackVersion || profile.minecraftVersion,
                    })}
                  </Text>
                )}
              </Box>
            )}
            {!ready && !error && (
              <Text fontSize="sm">
                {t(
                  preloadOnly
                    ? "CampusClientModal.preloadDescription"
                    : "CampusClientModal.description"
                )}
              </Text>
            )}
            <Box aria-live="polite">
              <HStack justify="space-between" mb={2}>
                <Text fontSize="sm">
                  {t(`CampusClientModal.phases.${phase}`, {
                    defaultValue: t("CampusClientModal.phases.preparing"),
                  })}
                </Text>
                {percent !== undefined && (
                  <Text fontSize="xs">{Math.floor(percent)}%</Text>
                )}
              </HStack>
              <Progress
                isIndeterminate={busy && percent === undefined}
                value={percent ?? 0}
                borderRadius="md"
                colorScheme={config.appearance.theme.primaryColor}
              />
              {!ready && !error && progress && progress.current > 0 && (
                <Text fontSize="xs" mt={1} className="secondary-text">
                  {size(progress.current)}
                  {progress.total ? ` / ${size(progress.total)}` : ""}
                </Text>
              )}
            </Box>
            {error && (
              <Alert status="error" borderRadius="md" alignItems="flex-start">
                <AlertIcon />
                <Text fontSize="sm">
                  {t(`CampusClientModal.errors.${error}`, {
                    defaultValue: t("CampusClientModal.errors.UNKNOWN"),
                  })}
                </Text>
              </Alert>
            )}
            {!ready && (
              <Text fontSize="xs" className="secondary-text">
                {t("CampusClientModal.preserveData")}
              </Text>
            )}
          </VStack>
        </ModalBody>
        <ModalFooter gap={2}>
          <Button size="sm" variant="ghost" onClick={handleClose}>
            {t(ready ? "General.close" : "General.cancel")}
          </Button>
          {!busy && error && (
            <Button
              size="sm"
              colorScheme={config.appearance.theme.primaryColor}
              onClick={canContinue ? handleContinue : handleRetry}
            >
              {t(
                canContinue && !preloadOnly
                  ? "CampusClientModal.continue"
                  : "CampusClientModal.retry"
              )}
            </Button>
          )}
        </ModalFooter>
      </ModalContent>
    </Modal>
  );
};

export default CampusClientModal;
