import {
  Badge,
  Box,
  Button,
  HStack,
  Icon,
  IconButton,
  Text,
  useColorModeValue,
} from "@chakra-ui/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  LuCheck,
  LuChevronDown,
  LuChevronUp,
  LuDownload,
  LuMegaphone,
  LuPlay,
  LuX,
} from "react-icons/lu";
import { CampusPackSummary } from "@/components/campus-mod-list";
import { useCampus } from "@/contexts/campus";
import { useLauncherConfig } from "@/contexts/config";

const AnnouncementBanner = () => {
  const { profile, preview, ended } = useCampus();
  const message = profile?.announcement.trim();
  if (!profile || !message) return null;

  // Dismissal only lasts for this notice in this window. Reopening a round is news too.
  const key = JSON.stringify([
    preview,
    profile.currentRound,
    profile.nextRound,
    profile.maintenance,
    ended,
    profile.serverAddress,
    profile.modpackVersion,
    profile.client?.preload,
    profile.client?.extraMods.map((mod) => mod.sha1),
    message,
  ]);
  return <Notice key={key} message={message} />;
};

const Notice = ({ message }: { message: string }) => {
  const { t } = useTranslation();
  const { config } = useLauncherConfig();
  const campus = useCampus();
  const { profile, ended, stale } = campus;
  const [expanded, setExpanded] = useState(false);
  const [dismissed, setDismissed] = useState(false);
  const color = config.appearance.theme.primaryColor;
  const background = useColorModeValue(`${color}.50`, `${color}.900`);
  const foreground = useColorModeValue(`${color}.800`, `${color}.100`);
  const border = useColorModeValue(`${color}.100`, `${color}.700`);
  if (dismissed || !profile) return null;

  const canOfferJoin =
    campus.preload || (profile.serverAddress && !ended && !profile.maintenance);
  return (
    <Box
      id="announcement-banner"
      aria-label={t("AnnouncementBanner.title")}
      flexShrink={0}
      px={{ base: 2, md: 4 }}
      py={1.5}
      bg={background}
      color={foreground}
      borderBottomWidth="1px"
      borderColor={border}
      minW={0}
      data-cow-scene-obstacle="rect"
    >
      <HStack minH="28px" spacing={2}>
        <Icon as={LuMegaphone} flexShrink={0} aria-hidden />
        <Text
          display={{ base: "none", md: "block" }}
          fontSize="sm"
          fontWeight="semibold"
          flexShrink={0}
        >
          {t("AnnouncementBanner.title")}
        </Text>
        {stale && (
          <Badge flexShrink={0} colorScheme="orange">
            {t("AnnouncementBanner.cached")}
          </Badge>
        )}
        <Text
          id="announcement-banner-message"
          role="status"
          aria-live="polite"
          fontSize="sm"
          flex={1}
          minW={0}
          noOfLines={1}
        >
          {expanded ? profile.serverName : message}
        </Text>
        {canOfferJoin ? (
          <Button
            id="announcement-campus-join"
            size="xs"
            colorScheme={color}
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
            isLoading={campus.joining}
            title={campus.hint}
            onClick={() => void campus.join()}
          >
            {campus.label}
          </Button>
        ) : (
          (ended || profile.maintenance) && (
            <Badge colorScheme={ended ? "gray" : "orange"} flexShrink={0}>
              {t(
                ended
                  ? "HomeServersCard.status.ended"
                  : "HomeServersCard.maintenance"
              )}
            </Badge>
          )
        )}
        <Button
          id="announcement-banner-details"
          size="xs"
          variant="ghost"
          colorScheme={color}
          rightIcon={expanded ? <LuChevronUp /> : <LuChevronDown />}
          aria-expanded={expanded}
          aria-controls="announcement-banner-full"
          onClick={() => setExpanded(!expanded)}
        >
          {t(
            expanded
              ? "AnnouncementBanner.collapse"
              : "AnnouncementBanner.details"
          )}
        </Button>
        <IconButton
          size="xs"
          variant="ghost"
          aria-label={t("AnnouncementBanner.dismiss")}
          title={t("AnnouncementBanner.dismiss")}
          icon={<LuX />}
          onClick={() => setDismissed(true)}
        />
      </HStack>
      {expanded && (
        <Box
          id="announcement-banner-full"
          maxH="28vh"
          overflowY="auto"
          mt={1}
          pl={6}
          pr={2}
          pb={1}
        >
          <Text
            fontSize="sm"
            whiteSpace="pre-wrap"
            overflowWrap="anywhere"
            userSelect="text"
          >
            {message}
          </Text>
          {profile.client && profile.modpackVersion && (
            <CampusPackSummary profile={profile} />
          )}
          {canOfferJoin && (
            <Text fontSize="xs" mt={1}>
              {campus.hint}
            </Text>
          )}
        </Box>
      )}
      {campus.joinError && (
        <Text fontSize="xs" pl={6}>
          {t(`HomeServersCard.${campus.joinError}`)}
        </Text>
      )}
    </Box>
  );
};

export default AnnouncementBanner;
