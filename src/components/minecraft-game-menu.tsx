import {
  Button,
  Menu,
  MenuButton,
  MenuItem,
  MenuList,
  Portal,
  Spinner,
  Text,
} from "@chakra-ui/react";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { LuChevronUp, LuPlay } from "react-icons/lu";
import { useCowDrop } from "@/contexts/cow-drop";
import { useToast } from "@/contexts/toast";
import { LaunchService, type MinecraftGameInfo } from "@/services/launch";

const MinecraftGameMenu = ({ interfaceB }: { interfaceB: boolean }) => {
  const { t } = useTranslation();
  const toast = useToast();
  const { isGameLaunchBlocked, canLaunchGame, clearCows } = useCowDrop();
  const [games, setGames] = useState<MinecraftGameInfo[] | null>(null);
  const [launching, setLaunching] = useState(false);
  const request = useRef(0);

  const refresh = async () => {
    const current = ++request.current;
    setGames(null);
    try {
      const result = await LaunchService.listMinecraftGames();
      if (current === request.current) setGames(result);
    } catch {
      if (current === request.current) setGames([]);
    }
  };

  const launch = async (game: MinecraftGameInfo["game"]) => {
    if (launching || !canLaunchGame()) return;
    setLaunching(true);
    try {
      await LaunchService.launchMinecraftGame(game);
      clearCows();
    } catch (error) {
      toast({
        id: "minecraft-game-launch-error",
        status: "error",
        title: t("LaunchPage.games.failed", {
          game: t(`LaunchPage.games.${game}`),
        }),
        description: t(
          error === "GAME_NOT_INSTALLED"
            ? "LaunchPage.games.changed"
            : "LaunchPage.games.retry"
        ),
      });
    } finally {
      setLaunching(false);
    }
  };

  return (
    <Menu isLazy placement="top-end" onOpen={refresh}>
      <MenuButton
        as={Button}
        data-cow-obstacle
        data-more-games
        size="sm"
        h={interfaceB ? 9 : 8}
        variant={interfaceB ? "outline" : "solid"}
        boxShadow="sm"
        rightIcon={<LuChevronUp />}
        isLoading={launching}
      >
        {t("LaunchPage.games.more")}
      </MenuButton>
      <Portal>
        <MenuList minW="16rem" maxH="65vh" overflowY="auto" shadow="lg">
          {games === null ? (
            <MenuItem isDisabled icon={<Spinner size="xs" />}>
              {t("LaunchPage.games.checking")}
            </MenuItem>
          ) : games.length === 0 ? (
            <MenuItem isDisabled>{t("LaunchPage.games.error")}</MenuItem>
          ) : (
            games.map(({ game, status }) => {
              const installed = status === "store" || status === "steam";
              return (
                <MenuItem
                  key={game}
                  data-game={game}
                  isDisabled={!installed || isGameLaunchBlocked || launching}
                  title={
                    installed && isGameLaunchBlocked
                      ? t("CowDropGame.launchBlocked")
                      : undefined
                  }
                  onClick={() => installed && void launch(game)}
                  justifyContent="space-between"
                  gap={4}
                  py={2}
                  fontSize="sm"
                  _disabled={{ opacity: 0.65, cursor: "default" }}
                >
                  <Text as="span" fontWeight="medium">
                    {t(`LaunchPage.games.${game}`)}
                  </Text>
                  <Text
                    as="span"
                    display="flex"
                    gap={1.5}
                    alignItems="center"
                    fontSize="xs"
                  >
                    {status === "steam"
                      ? "Steam"
                      : status === "store"
                        ? "Microsoft Store"
                        : t(`LaunchPage.games.${status}`)}
                    {installed && <LuPlay />}
                  </Text>
                </MenuItem>
              );
            })
          )}
        </MenuList>
      </Portal>
    </Menu>
  );
};

export default MinecraftGameMenu;
