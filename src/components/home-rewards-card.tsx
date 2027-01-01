import {
  Badge,
  Box,
  Button,
  Divider,
  HStack,
  Icon,
  Text,
  VStack,
  useColorModeValue,
} from "@chakra-ui/react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { LuChevronDown, LuExternalLink, LuGift } from "react-icons/lu";
import { CommonIconButton } from "@/components/common/common-icon-button";
import { useToast } from "@/contexts/toast";
import { useCommunityFeed } from "@/hooks/use-community-feed";
import { rewardState, safeCommunityUrl } from "@/utils/community";

const HomeRewardsCard = ({
  expanded,
  onToggle,
}: {
  expanded: boolean;
  onToggle: () => void;
}) => {
  const { t, i18n } = useTranslation();
  const toast = useToast();
  const hover = useColorModeValue("blackAlpha.50", "whiteAlpha.50");
  const { feed, loading, failed, stale, refresh } = useCommunityFeed();
  const [now, setNow] = useState(0);
  useEffect(() => {
    const update = () => setNow(Date.now());
    update();
    const timer = setInterval(update, 30000);
    document.addEventListener("visibilitychange", update);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", update);
    };
  }, []);
  const offers = (now ? (feed?.rewards ?? []) : []).filter(
    (offer) => rewardState(offer, now) !== "expired"
  );
  if (!offers.length) return null;
  const visibleOffers = expanded ? offers : offers.slice(0, 1);
  const contentId = expanded ? "home-rewards-details" : "home-rewards-summary";
  const handleOpen = async (url: string) => {
    if (!safeCommunityUrl(url)) return;
    try {
      await openUrl(url);
    } catch {
      toast({ title: t("Community.openFailed"), status: "error" });
    }
  };
  const displayDate = (date: string) =>
    /^\d{4}-\d{2}-\d{2}$/.test(date)
      ? date
      : new Date(date).toLocaleString(i18n.language);
  return (
    <>
      <Box mx="16px">
        <Divider />
      </Box>
      <Box
        as="button"
        type="button"
        id="home-rewards-toggle"
        onClick={onToggle}
        aria-expanded={expanded}
        aria-controls={contentId}
        w="100%"
        px="16px"
        minH="44px"
        display="flex"
        alignItems="center"
        gap="12px"
        textAlign="left"
        _hover={{ bg: hover }}
        _focusVisible={{
          outline: "2px solid",
          outlineColor: "blue.400",
          outlineOffset: "-2px",
        }}
      >
        <Icon
          as={LuGift}
          boxSize="17px"
          color="var(--home-accent)"
          flexShrink={0}
        />
        <Text as="span" fontSize="13px" fontWeight="semibold" flexShrink={0}>
          {t("HomeRewardsCard.title")}
        </Text>
        <Text
          as="span"
          flex={1}
          minW={0}
          isTruncated
          fontSize="12px"
          className="secondary-text"
        >
          {offers[0].title}
        </Text>
        {offers.length > 1 && <Badge colorScheme="blue">{offers.length}</Badge>}
        <Icon
          as={LuChevronDown}
          boxSize="15px"
          flexShrink={0}
          className="secondary-text"
          transform={expanded ? "rotate(180deg)" : undefined}
        />
      </Box>
      <VStack
        id={contentId}
        align="stretch"
        spacing={3}
        px="16px"
        pb={expanded ? 4 : 2}
        lineHeight="short"
      >
        {visibleOffers.map((offer, index) => {
          const state = rewardState(offer, now);
          return (
            <Box key={offer.id} data-reward-id={offer.id}>
              {index > 0 && <Divider mb={3} />}
              <HStack spacing={2} mb={1}>
                <Text
                  flex={1}
                  minW={0}
                  fontWeight="bold"
                  fontSize="sm"
                  noOfLines={2}
                  title={offer.title}
                >
                  {offer.title}
                </Text>
                <Button
                  size="xs"
                  colorScheme="blue"
                  variant="outline"
                  rightIcon={<LuExternalLink />}
                  isDisabled={state === "upcoming"}
                  onClick={() => void handleOpen(offer.claimUrl)}
                >
                  {t(
                    state === "codeOnly"
                      ? "HomeRewardsCard.redeem"
                      : "HomeRewardsCard.claim"
                  )}
                </Button>
              </HStack>
              <HStack spacing={2} flexWrap="wrap">
                <Badge
                  colorScheme={
                    state === "codeOnly"
                      ? "orange"
                      : state === "upcoming"
                        ? "gray"
                        : "green"
                  }
                >
                  {t(`HomeRewardsCard.state.${state}`)}
                </Badge>
                <Badge colorScheme="blue">
                  {t(`Community.edition.${offer.edition}`)}
                </Badge>
                <Text fontSize="xs" className="secondary-text">
                  {t(`Community.kind.${offer.kind}`)}
                </Text>
                <Button
                  size="xs"
                  variant="ghost"
                  ml="auto"
                  onClick={() => void handleOpen(offer.sourceUrl)}
                >
                  {t("HomeRewardsCard.rules")}
                </Button>
              </HStack>
              {expanded && (
                <>
                  <Text
                    fontSize="xs"
                    mt={1}
                    whiteSpace="pre-wrap"
                    overflowWrap="anywhere"
                  >
                    {offer.description}
                  </Text>
                  {state === "codeOnly" && (
                    <Text
                      color="orange.500"
                      fontWeight="bold"
                      fontSize="xs"
                      mt={1}
                    >
                      {t("HomeRewardsCard.codeOnlyHint")}
                    </Text>
                  )}
                  <VStack align="stretch" spacing={0.5} mt={2}>
                    {[
                      ["startsAt", offer.startsAt],
                      ["earnUntil", offer.earnUntil],
                      ["redeemUntil", offer.redeemUntil],
                    ].map(
                      ([key, date]) =>
                        date && (
                          <Text
                            key={key}
                            fontSize="xs"
                            className="secondary-text"
                          >
                            {t(`Community.fields.${key}`)}：{displayDate(date)}
                          </Text>
                        )
                    )}
                    {offer.noEndDate && (
                      <Text fontSize="xs" className="secondary-text">
                        {t("HomeRewardsCard.noEndDate")}
                      </Text>
                    )}
                  </VStack>
                </>
              )}
            </Box>
          );
        })}

        {expanded && (
          <>
            <HStack justify="space-between">
              <Button
                size="xs"
                variant="ghost"
                leftIcon={<Icon as={LuExternalLink} />}
                onClick={() =>
                  void handleOpen("https://www.minecraft.net/en-us/articles")
                }
              >
                {t("HomeRewardsCard.officialNews")}
              </Button>
              <CommonIconButton
                icon="refresh"
                size="xs"
                isLoading={loading}
                onClick={() => void refresh()}
              />
            </HStack>
            <Text fontSize="xs" className="secondary-text">
              {t("HomeRewardsCard.rulesHint")}
            </Text>
            {(failed || stale) && feed && (
              <Text fontSize="xs" color="orange.400">
                {t("Community.stale")}
              </Text>
            )}
          </>
        )}
      </VStack>
    </>
  );
};

export default HomeRewardsCard;
