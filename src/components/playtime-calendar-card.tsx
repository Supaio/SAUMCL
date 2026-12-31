import {
  Box,
  Divider,
  HStack,
  Icon,
  SimpleGrid,
  Text,
  Tooltip,
  VStack,
  useColorModeValue,
} from "@chakra-ui/react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { LuCalendarDays, LuChevronDown, LuInfo } from "react-icons/lu";
import { CommonIconButton } from "@/components/common/common-icon-button";
import { useHomeTileSize } from "@/components/common/home-tile";
import { PlaytimeStats } from "@/models/playtime";
import { PlaytimeService } from "@/services/playtime";
import {
  playtimeDuration,
  playtimeMonth,
  summarizePlaytime,
} from "@/utils/playtime";

const PlaytimeCalendarCard = ({
  expanded,
  onToggle,
}: {
  expanded: boolean;
  onToggle: () => void;
}) => {
  const { t, i18n } = useTranslation();
  const rect = useHomeTileSize("home-compact");
  const tight = !!rect && rect.width < 334;
  const inset = tight ? "10px" : "16px";
  const hover = useColorModeValue("blackAlpha.50", "whiteAlpha.50");
  const [stats, setStats] = useState<PlaytimeStats | null>(null);
  const [now, setNow] = useState<Date | null>(null);
  const [loading, setLoading] = useState(true);
  const [failed, setFailed] = useState(false);
  const refreshRef = useRef<(() => Promise<void>) | null>(null);
  const dayBackground = useColorModeValue("blackAlpha.50", "whiteAlpha.100");
  const playedBackground = useColorModeValue(
    "blue.100",
    "var(--home-day-low, var(--chakra-colors-blue-800))"
  );

  useEffect(() => {
    let active = true;
    let pending = false;
    const handleRefresh = async () => {
      if (pending || document.visibilityState === "hidden") return;
      pending = true;
      setLoading(true);
      setNow(new Date());
      try {
        const next = await PlaytimeService.retrieveStats();
        if (active) {
          setStats(next);
          setFailed(false);
        }
      } catch {
        if (active) setFailed(true);
      } finally {
        pending = false;
        if (active) setLoading(false);
      }
    };
    refreshRef.current = handleRefresh;
    void handleRefresh();
    const timer = setInterval(() => void handleRefresh(), 30000);
    const handleVisible = () => {
      if (document.visibilityState === "visible") void handleRefresh();
    };
    document.addEventListener("visibilitychange", handleVisible);
    return () => {
      active = false;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", handleVisible);
      refreshRef.current = null;
    };
  }, []);

  const summary = stats && now ? summarizePlaytime(stats, now) : null;
  const month =
    expanded && stats && now ? playtimeMonth(now, stats.dailySeconds) : [];
  const trackingInfo = stats
    ? [
        t("PlaytimeCalendarCard.localTime"),
        t("PlaytimeCalendarCard.trackingNote", {
          date: stats.trackingStartedAt,
        }),
        stats.historicalSeconds > 0 &&
          t("PlaytimeCalendarCard.includesHistory"),
      ]
        .filter(Boolean)
        .join(" · ")
    : "";
  const duration = (seconds: number) =>
    t("PlaytimeCalendarCard.duration", playtimeDuration(seconds));
  const compactTime = (seconds: number, total: boolean) => {
    const value = playtimeDuration(seconds);
    if (!value.hours) return t("PlaytimeCalendarCard.minutes", value);
    if (
      tight ||
      value.hours >= (total ? 100 : 10) ||
      (!total && i18n.language === "en")
    )
      return t("PlaytimeCalendarCard.shortDuration", value);
    return total
      ? t("PlaytimeCalendarCard.summaryDuration", value)
      : duration(seconds);
  };
  const weekdays = expanded
    ? Array.from({ length: 7 }, (_, day) =>
        new Intl.DateTimeFormat(i18n.language, { weekday: "narrow" }).format(
          new Date(2026, 0, 5 + day, 12)
        )
      )
    : [];

  return (
    <>
      <Box mx={inset}>
        <Divider />
      </Box>
      <Box
        as="button"
        type="button"
        id="home-calendar-toggle"
        onClick={onToggle}
        aria-label={t("PlaytimeCalendarCard.title")}
        aria-describedby={
          summary ? "playtime-today playtime-week playtime-total" : undefined
        }
        aria-expanded={expanded}
        aria-controls="home-calendar-details"
        w="100%"
        display="flex"
        alignItems="center"
        textAlign="left"
        gap={tight ? "8px" : "12px"}
        px={inset}
        minH={`${Math.max(64, Math.round((rect?.height ?? 121) * 0.54) - 1)}px`}
        _hover={{ bg: hover }}
        _focusVisible={{
          outline: "2px solid",
          outlineColor: "blue.400",
          outlineOffset: "-2px",
        }}
      >
        <Box as="span" position="relative" flexShrink={0}>
          <Icon
            as={LuCalendarDays}
            boxSize="17px"
            display="block"
            color="var(--home-accent)"
          />
          {stats && stats.activeSessions > 0 && (
            <Box
              as="span"
              role="status"
              title={t("PlaytimeCalendarCard.playing")}
              aria-label={t("PlaytimeCalendarCard.playing")}
              position="absolute"
              right="-3px"
              bottom="-3px"
              boxSize="7px"
              borderRadius="full"
              bg="green.400"
            />
          )}
        </Box>
        {summary ? (
          [
            { key: "today", seconds: summary.todaySeconds },
            { key: "week", seconds: summary.weekSeconds },
            { key: "total", seconds: summary.totalSeconds },
          ].map(({ key, seconds }) => (
            <Box as="span" key={key} minW={0} flex={key === "total" ? 1.35 : 1}>
              <Text
                as="span"
                display="block"
                fontSize="11.5px"
                fontWeight="medium"
                className="secondary-text"
              >
                {t(`PlaytimeCalendarCard.${key}`)}
              </Text>
              <Text
                as="span"
                id={`playtime-${key}`}
                display="block"
                mt="5px"
                fontSize={tight ? "12px" : "13px"}
                fontWeight="semibold"
                sx={{ fontVariantNumeric: "tabular-nums" }}
                isTruncated
                title={duration(seconds)}
              >
                {compactTime(seconds, key === "total")}
              </Text>
            </Box>
          ))
        ) : (
          <Text as="span" flex={1} fontSize="xs" className="secondary-text">
            {t(
              failed
                ? "PlaytimeCalendarCard.loadFailed"
                : "PlaytimeCalendarCard.loading"
            )}
          </Text>
        )}
        <Icon
          as={LuChevronDown}
          boxSize="15px"
          flexShrink={0}
          className="secondary-text"
          transform={expanded ? "rotate(180deg)" : undefined}
        />
      </Box>
      {expanded && (
        <Box mx={inset} pb="15px" id="home-calendar-details">
          <Divider />
          <HStack py={2} spacing={2}>
            <Text fontSize="14px" fontWeight="semibold" mr="auto">
              {now
                ? new Intl.DateTimeFormat(i18n.language, {
                    year: "numeric",
                    month: "long",
                  }).format(now)
                : t("PlaytimeCalendarCard.title")}
            </Text>
            {trackingInfo && (
              <Tooltip label={trackingInfo}>
                <Box
                  as="span"
                  display="inline-flex"
                  tabIndex={0}
                  aria-label={trackingInfo}
                >
                  <Icon as={LuInfo} boxSize={3.5} className="secondary-text" />
                </Box>
              </Tooltip>
            )}
            <CommonIconButton
              icon="refresh"
              size="xs"
              isLoading={loading}
              onClick={() => void refreshRef.current?.()}
            />
          </HStack>
          {summary && stats && (
            <VStack align="stretch" spacing={3}>
              <SimpleGrid
                columns={7}
                spacing="4px"
                lineHeight="20px"
                textAlign="center"
                fontSize="12px"
                aria-label={t("PlaytimeCalendarCard.monthLabel")}
              >
                {weekdays.map((label, index) => (
                  <Text key={`weekday-${index}`} className="secondary-text">
                    {label}
                  </Text>
                ))}
                {month.map((day, index) =>
                  day ? (
                    <Tooltip
                      key={day.key}
                      label={`${day.key} · ${duration(day.seconds)}`}
                      openDelay={350}
                    >
                      <Box
                        as="span"
                        tabIndex={0}
                        aria-label={`${day.key} · ${duration(day.seconds)}`}
                        data-date={day.key}
                        data-played={day.seconds > 0 ? "true" : "false"}
                        minH="26px"
                        display="flex"
                        alignItems="center"
                        justifyContent="center"
                        borderRadius="md"
                        borderWidth="1px"
                        borderColor={
                          day.today ? "var(--home-accent)" : "transparent"
                        }
                        fontWeight={day.today ? "bold" : "normal"}
                        bg={
                          day.seconds >= 10800
                            ? "var(--home-day-high)"
                            : day.seconds >= 3600
                              ? "var(--home-day-medium)"
                              : day.seconds > 0
                                ? playedBackground
                                : dayBackground
                        }
                        color={
                          day.seconds >= 10800
                            ? "var(--home-day-high-text)"
                            : day.seconds >= 3600
                              ? "white"
                              : undefined
                        }
                      >
                        {day.day}
                      </Box>
                    </Tooltip>
                  ) : (
                    <Box key={`empty-${index}`} />
                  )
                )}
              </SimpleGrid>

              <HStack
                justify="space-between"
                className="secondary-text"
                fontSize="12px"
              >
                <Text id="playtime-week-days">
                  {t("PlaytimeCalendarCard.week")}{" "}
                  {t("PlaytimeCalendarCard.weekDays", {
                    count: summary.weekDays,
                  })}
                </Text>
                <Text id="playtime-total-days">
                  {t("PlaytimeCalendarCard.total")}{" "}
                  {t("PlaytimeCalendarCard.totalDays", {
                    count: summary.totalDays,
                  })}
                </Text>
              </HStack>
              {(failed || stats.saveFailed) && (
                <Text fontSize="xs" color="orange.400">
                  {t(
                    stats.saveFailed
                      ? "PlaytimeCalendarCard.saveFailed"
                      : "PlaytimeCalendarCard.refreshFailed"
                  )}
                </Text>
              )}
            </VStack>
          )}
        </Box>
      )}
    </>
  );
};

export default PlaytimeCalendarCard;
