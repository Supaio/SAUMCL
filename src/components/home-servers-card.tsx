import {
  Badge,
  Box,
  Button,
  Divider,
  HStack,
  Icon,
  Select,
  Spinner,
  Text,
  VStack,
  useColorModeValue,
} from "@chakra-ui/react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { LuBox, LuCheck, LuDownload, LuPlay } from "react-icons/lu";
import { CampusPackSummary } from "@/components/campus-mod-list";
import { CommonIconButton } from "@/components/common/common-icon-button";
import { useHomeTileSize } from "@/components/common/home-tile";
import { useCampus } from "@/contexts/campus";
import { useCowDrop } from "@/contexts/cow-drop";
import { useGlobalData } from "@/contexts/global-data";
import { useSharedModals } from "@/contexts/shared-modal";
import { useToast } from "@/contexts/toast";
import { HomeServer, InstanceServers } from "@/models/home-servers";
import { GameServerInfo } from "@/models/instance/misc";
import { HomeServersService } from "@/services/home-servers";
import { buildHomeServers, normalizeServerAddress } from "@/utils/home-servers";

const HomeServersCard = ({
  moveHandle,
  expanded,
  onToggle,
}: {
  moveHandle: ReactNode;
  expanded: boolean;
  onToggle: () => void;
}) => {
  const { t } = useTranslation();
  const rect = useHomeTileSize("home-compact");
  const narrow = !!rect && rect.width < 394;
  const tight = !!rect && rect.width < 320;
  const warning = useColorModeValue("orange.800", "#ffdb9c");
  const online = useColorModeValue("green.800", "green.200");
  const toast = useToast();
  const { selectedInstance } = useGlobalData();
  const { isGameLaunchBlocked } = useCowDrop();
  const { openSharedModal } = useSharedModals();
  const campus = useCampus();
  const { profile, stale, ended, instanceList } = campus;
  const campusAddress = normalizeServerAddress(profile?.serverAddress ?? "");
  const instances = useMemo(
    () =>
      (instanceList || []).map(({ id, name, version }) => ({
        id,
        name,
        version,
      })),
    [instanceList]
  );
  const [groups, setGroups] = useState<InstanceServers[]>([]);
  const [pings, setPings] = useState<Record<string, GameServerInfo>>({});
  const [refreshingLocal, setRefreshing] = useState(false);
  const [localFailed, setFailed] = useState(false);
  const refreshing = refreshingLocal || campus.pending;
  const failed = localFailed || campus.failed;
  const [incomplete, setIncomplete] = useState(false);
  const [picks, setPicks] = useState<Record<string, string>>({});
  const refreshRef = useRef<(() => Promise<void>) | null>(null);

  useEffect(() => {
    if (!expanded) return;
    let active = true;
    let pending = false;
    const refresh = async () => {
      if (pending || document.visibilityState === "hidden") return;
      pending = true;
      setRefreshing(true);
      try {
        const local = await HomeServersService.retrieveLocal(instances);
        if (!active) return;
        setGroups(local.groups);
        setIncomplete(local.incomplete);
        const addresses = new Set(
          local.groups.flatMap(({ servers }) =>
            servers.map(({ ip }) => normalizeServerAddress(ip)).filter(Boolean)
          )
        );
        addresses.delete(campusAddress);
        const results = addresses.size
          ? await HomeServersService.queryAddresses([...addresses])
          : [];
        if (!active) return;
        setPings(
          Object.fromEntries(
            results.map((ping) => [normalizeServerAddress(ping.ip), ping])
          )
        );
        setFailed(false);
      } catch {
        if (active) setFailed(true);
      } finally {
        pending = false;
        if (active) setRefreshing(false);
      }
    };
    refreshRef.current = refresh;
    void refresh();
    const timer = setInterval(() => void refresh(), 60000);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      active = false;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", refresh);
      if (refreshRef.current === refresh) refreshRef.current = null;
    };
  }, [expanded, instances, campusAddress]);

  const rows = expanded && profile ? buildHomeServers(profile, groups) : [];
  const name = profile?.serverName;
  const shortName =
    !name || name === "四川农业大学川泷MC服"
      ? t("HomeServersCard.shortName")
      : name;
  const status = ended
    ? "ended"
    : profile?.maintenance
      ? "maintenance"
      : !profile
        ? campus.failed
          ? "unavailable"
          : "checking"
        : !campusAddress
          ? "pending"
          : !campus.ping?.isQueried
            ? "checking"
            : campus.ping.online
              ? "online"
              : "offline";
  const statusText = t(
    status === "maintenance" || status === "unavailable"
      ? `HomeServersCard.${status}`
      : `HomeServersCard.status.${status}`
  );
  const stackStatus = tight || ended || statusText.length > 9;
  const handleCopy = async (address: string) => {
    try {
      await writeText(address);
      toast({ title: t("HomeServersCard.copied"), status: "success" });
    } catch {
      toast({ title: t("HomeServersCard.copyFailed"), status: "error" });
    }
  };

  const selectedFor = (row: HomeServer) =>
    row.campus
      ? campus.current
      : row.instances.find(({ id }) => id === picks[row.id]) ||
        row.instances.find(({ id }) => id === selectedInstance?.id) ||
        row.instances[0];

  const handleLaunch = (row: HomeServer) => {
    const instance = selectedFor(row);
    if (!instance || !row.address || isGameLaunchBlocked) return;
    openSharedModal("launch", {
      instanceId: instance.id,
      quickPlayMultiplayer: row.address,
    });
  };

  return (
    <>
      <HStack
        minH={`${Math.max(56, Math.round((rect?.height ?? 121) * 0.46))}px`}
        px={tight ? "10px" : "16px"}
        spacing={tight ? "8px" : "12px"}
      >
        {moveHandle}
        <Box
          as="button"
          type="button"
          id="home-servers-toggle"
          onClick={onToggle}
          flex={1}
          minW={0}
          aria-expanded={expanded}
          aria-controls="home-servers-details"
          title={name || t("HomeServersCard.title")}
          textAlign="left"
          py="8px"
          borderRadius="md"
          _hover={{ color: "var(--home-accent)" }}
        >
          <Box
            as="span"
            display="flex"
            alignItems={stackStatus ? "flex-start" : "center"}
            flexDirection={stackStatus ? "column" : "row"}
            gap={stackStatus ? "3px" : "11px"}
          >
            <Text
              as="span"
              maxW="100%"
              isTruncated
              fontSize="15px"
              fontWeight="semibold"
            >
              {shortName}
            </Text>
            <Box
              as="span"
              display="inline-flex"
              alignItems="center"
              flexShrink={0}
              gap="6px"
              fontSize="12px"
              color={
                status === "online"
                  ? online
                  : status === "checking" || status === "pending"
                    ? undefined
                    : warning
              }
            >
              <Box
                as="span"
                bg="currentColor"
                boxSize="6px"
                borderRadius="full"
              />
              {statusText}
            </Box>
          </Box>
        </Box>
        <Button
          id="campus-server-button"
          size="xs"
          flexShrink={0}
          minW={tight ? 0 : "87px"}
          h="27px"
          px={tight ? "6px" : "10px"}
          fontSize="12px"
          colorScheme={campus.disabled ? "gray" : "blue"}
          leftIcon={
            campus.preloaded ? (
              <LuCheck />
            ) : campus.preload ? (
              <LuDownload />
            ) : (
              <LuPlay />
            )
          }
          isDisabled={campus.disabled}
          title={campus.hint}
          aria-label={campus.label}
          isLoading={campus.joining}
          onClick={() => void campus.join()}
        >
          {campus.preload || stale
            ? campus.label
            : t("HomeServersCard.quickJoin")}
        </Button>
      </HStack>
      {campus.joinError && (
        <Text role="alert" fontSize="xs" color={warning} px="16px" pb={3}>
          {t(`HomeServersCard.${campus.joinError}`)}
        </Text>
      )}
      {expanded && (
        <Box mx="16px" pb={4} id="home-servers-details">
          <Divider />
          <HStack py={2}>
            <Text fontSize="sm" fontWeight="semibold" mr="auto">
              {t("HomeServersCard.title")}
            </Text>
            {refreshing && <Spinner size="xs" />}
            <CommonIconButton
              icon="refresh"
              size="xs"
              variant="ghost"
              isDisabled={refreshing}
              onClick={() => {
                void campus.refresh();
                void refreshRef.current?.();
              }}
            />
          </HStack>
          <VStack align="stretch" spacing={3}>
            {rows.map((row, index) => {
              const candidates = row.campus ? campus.candidates : row.instances;
              const ping = row.campus
                ? campus.ping
                : pings[normalizeServerAddress(row.address)];
              const current = selectedFor(row);
              const status =
                row.campus && ended
                  ? "ended"
                  : !row.address
                    ? "pending"
                    : !ping?.isQueried
                      ? "checking"
                      : ping.online
                        ? "online"
                        : "offline";
              const launchDisabled = row.campus
                ? campus.disabled
                : !current || !row.address || isGameLaunchBlocked;
              const name = (
                <HStack spacing={2} minW={0}>
                  <Text
                    fontSize="sm"
                    fontWeight="semibold"
                    noOfLines={1}
                    title={row.name}
                  >
                    {row.name}
                  </Text>
                  {row.campus && (
                    <Badge colorScheme="blue" flexShrink={0}>
                      {t("HomeServersCard.pinned")}
                    </Badge>
                  )}
                </HStack>
              );
              const copyButton = (
                <CommonIconButton
                  icon="copy"
                  size="xs"
                  variant="ghost"
                  isDisabled={!row.address}
                  onClick={() => void handleCopy(row.address)}
                />
              );
              return (
                <Box key={row.id}>
                  {index === 1 && <Divider mb={3} />}
                  {narrow && (
                    <HStack
                      justify="space-between"
                      lineHeight="shorter"
                      mb={0.5}
                    >
                      {name}
                      {copyButton}
                    </HStack>
                  )}
                  <HStack align="flex-start" spacing={2}>
                    <Box
                      position="relative"
                      mt={0.5}
                      flexShrink={0}
                      display={narrow ? "none" : undefined}
                    >
                      <Box p={2} borderRadius="md" bg="blackAlpha.100">
                        <Icon
                          as={LuBox}
                          boxSize={6}
                          color="var(--home-accent)"
                        />
                      </Box>
                      <Box
                        position="absolute"
                        right={-0.5}
                        bottom={-0.5}
                        boxSize={2.5}
                        borderRadius="full"
                        bg={
                          status === "online"
                            ? "green.400"
                            : status === "offline"
                              ? "orange.400"
                              : "gray.400"
                        }
                      />
                    </Box>
                    <VStack
                      flex={1}
                      minW={0}
                      align="stretch"
                      spacing={1}
                      lineHeight="short"
                    >
                      {!narrow && name}
                      <Text
                        fontSize="xs"
                        className="secondary-text"
                        overflowWrap="anywhere"
                      >
                        {row.address || t("HomeServersCard.addressPending")}
                      </Text>
                      <HStack spacing={2} flexWrap="wrap">
                        <Text
                          fontSize="xs"
                          fontWeight={status === "ended" ? "bold" : "normal"}
                        >
                          {t(`HomeServersCard.status.${status}`)}
                        </Text>
                        {status === "online" && ping && (
                          <Text fontSize="xs" className="secondary-text">
                            {t("HomeServersCard.players", {
                              online: ping.playersOnline ?? 0,
                              max: ping.playersMax ?? "?",
                            })}
                            {ping.latency != null && ` · ${ping.latency} ms`}
                          </Text>
                        )}
                        {row.campus && profile?.maintenance && !ended && (
                          <Badge colorScheme="orange">
                            {t("HomeServersCard.maintenance")}
                          </Badge>
                        )}
                      </HStack>
                      {row.campus && profile && (
                        <HStack spacing={2} flexWrap="wrap">
                          {profile.currentRound != null && (
                            <Text fontSize="xs" className="secondary-text">
                              {t("HomeServersCard.currentRound", {
                                round: profile.currentRound,
                              })}
                            </Text>
                          )}
                          {profile.nextRound != null && (
                            <Text fontSize="xs" color="var(--home-accent)">
                              {t("HomeServersCard.nextRound", {
                                round: profile.nextRound,
                              })}
                            </Text>
                          )}
                        </HStack>
                      )}
                      {row.campus && profile?.announcement && (
                        <Text
                          fontSize="xs"
                          noOfLines={2}
                          overflowWrap="anywhere"
                        >
                          {profile.announcement}
                        </Text>
                      )}
                      {candidates.length > 1 ? (
                        <Select
                          id={row.campus ? "campus-instance-select" : undefined}
                          size="xs"
                          maxW="100%"
                          aria-label={t("HomeServersCard.chooseInstance")}
                          value={current?.id ?? ""}
                          placeholder={
                            !current
                              ? t("HomeServersCard.chooseCampusInstance")
                              : undefined
                          }
                          onChange={(event) => {
                            if (row.campus) {
                              campus.select(event.target.value);
                            } else {
                              setPicks((previous) => ({
                                ...previous,
                                [row.id]: event.target.value,
                              }));
                            }
                          }}
                        >
                          {candidates.map((instance) => (
                            <option key={instance.id} value={instance.id}>
                              {instance.name} · {instance.version}
                            </option>
                          ))}
                        </Select>
                      ) : (
                        current && (
                          <Text fontSize="xs" className="secondary-text">
                            {t(
                              row.campus
                                ? "HomeServersCard.campusInstance"
                                : "HomeServersCard.instance",
                              {
                                name: current.name,
                                version: current.version,
                              }
                            )}
                          </Text>
                        )
                      )}
                      {row.campus && profile?.modpackVersion && (
                        <CampusPackSummary profile={profile} />
                      )}
                      {row.campus &&
                        row.address &&
                        !current &&
                        !ended &&
                        !profile?.maintenance && (
                          <Text fontSize="xs" className="secondary-text">
                            {campus.hint}
                          </Text>
                        )}
                    </VStack>
                    <VStack
                      spacing={0}
                      align="flex-end"
                      alignSelf={narrow ? "center" : undefined}
                    >
                      {!narrow && copyButton}
                      {!row.campus && (
                        <CommonIconButton
                          icon="launch"
                          label={t("HomeServersCard.join")}
                          size="xs"
                          variant="ghost"
                          isDisabled={Boolean(launchDisabled)}
                          onClick={() => handleLaunch(row)}
                        />
                      )}
                    </VStack>
                  </HStack>
                </Box>
              );
            })}
            {!profile && (
              <Text fontSize="sm" className="secondary-text">
                {t(
                  failed
                    ? "HomeServersCard.loadFailed"
                    : "HomeServersCard.loading"
                )}
              </Text>
            )}
            {(failed || stale || incomplete) && profile && (
              <Text fontSize="xs" color="orange.400">
                {t(
                  incomplete
                    ? "HomeServersCard.incomplete"
                    : "HomeServersCard.refreshFailed"
                )}
              </Text>
            )}
          </VStack>
        </Box>
      )}
    </>
  );
};

export default HomeServersCard;
