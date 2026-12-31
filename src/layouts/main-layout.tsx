import {
  Box,
  Button,
  Center,
  Flex,
  HStack,
  Link,
  Text,
  useColorMode,
  useColorModeValue,
  useDisclosure,
} from "@chakra-ui/react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { appDataDir, appLogDir, join } from "@tauri-apps/api/path";
import { openPath, openUrl } from "@tauri-apps/plugin-opener";
import { exit } from "@tauri-apps/plugin-process";
import { t } from "i18next";
import { useRouter } from "next/router";
import { useCallback, useEffect, useRef, useState } from "react";
import { Trans } from "react-i18next";
import {
  LuGrid2X2Plus,
  LuLanguages,
  LuPackagePlus,
  LuScrollText,
} from "react-icons/lu";
import { BeatLoader } from "react-spinners";
import AnnouncementBanner from "@/components/announcement-banner";
import AdvancedCard from "@/components/common/advanced-card";
import CowDropGame from "@/components/cow-drop-game";
import DevToolbar from "@/components/dev/dev-toolbar";
import LanguageMenu from "@/components/language-menu";
import StarUsModal from "@/components/modals/star-us-modal";
import WelcomeAndTermsModal from "@/components/modals/welcome-and-terms-modal";
import {
  FileDnDProvider,
  useFileDnD,
} from "@/components/special/file-dnd-overlay";
import { useGuidedTour } from "@/components/special/guided-tour-provider";
import WindowTitlebar from "@/components/window-titlebar";
import { CampusProvider } from "@/contexts/campus";
import { useLauncherConfig } from "@/contexts/config";
import { useCowDrop } from "@/contexts/cow-drop";
import { useExtensionHost } from "@/contexts/extension/host";
import { useSharedModals } from "@/contexts/shared-modal";
import ApplicationFrame from "@/layouts/application-frame";
import { isDev } from "@/utils/env";
import { isPausedFeatureRoute, launcherFeatures } from "@/utils/features";

interface MainLayoutProps {
  children: React.ReactNode;
}

const MainLayout = ({ children }: MainLayoutProps) => {
  const router = useRouter();
  const isStandAlone = router.pathname.startsWith("/standalone");
  const isPausedPage = isPausedFeatureRoute(router.pathname);
  const { config, update, newerVersion } = useLauncherConfig();
  const primaryColor = config.appearance.theme.primaryColor;
  const { colorMode } = useColorMode();
  const isDarkenBg =
    colorMode === "dark" && config.appearance.background.autoDarken;
  const { openGenericConfirmDialog, openSharedModal, modalStates } =
    useSharedModals();
  const { isOpen: isGuidedTourOpen } = useGuidedTour();

  const [bgImgSrc, setBgImgSrc] = useState<string>("");
  const isStartupFlowStarted = useRef(false);
  const notifiedVersion = useRef("");

  useEffect(() => {
    if (isPausedPage) router.replace("/settings/general");
  }, [isPausedPage, router]);

  const {
    isOpen: isWelcomeAndTermsModalOpen,
    onOpen: onWelcomeAndTermsModalOpen,
    onClose: onWelcomeAndTermsModalClose,
  } = useDisclosure();

  const {
    isOpen: isStarUsModalOpen,
    onOpen: onStarUsModalOpen,
    onClose: onStarUsModalClose,
  } = useDisclosure();

  const [cowDropRequest, setCowDropRequest] = useState(0);
  const { cowCount, cowCapacity, grayCowCount } = useCowDrop();
  const isCowDropDisabled =
    cowCount >= cowCapacity ||
    isWelcomeAndTermsModalOpen ||
    isStarUsModalOpen ||
    isGuidedTourOpen ||
    Object.values(modalStates).some((modal) => modal.isOpen);

  const openUnavailableExePathDialog = useCallback(
    (onContinue: () => void) => {
      openGenericConfirmDialog({
        title: t("UnavailableExePathAlertDialog.dialog.title"),
        body: t("UnavailableExePathAlertDialog.dialog.content"),
        btnCancel: t("UnavailableExePathAlertDialog.dialog.btnContinue"),
        onCancelCallback: onContinue,
        btnOK: t("General.exit"),
        onOKCallback: () => exit(0),
        footerLeft: (
          <HStack spacing={2}>
            <LuLanguages />
            <LanguageMenu placement="top" />
          </HStack>
        ),
        isAlert: true,
        closeOnEsc: false,
        closeOnOverlayClick: false,
        showCloseBtn: false,
      });
    },
    [openGenericConfirmDialog]
  );

  const openLastExitedAbnormallyDialog = useCallback(
    (onContinue: () => void) => {
      openGenericConfirmDialog({
        title: t("LastExitedAbnormallyDialog.dialog.title"),
        btnCancel: "",
        showSuppressBtn: true,
        suppressKey: "lastExitedAbnormally",
        onOKCallback: onContinue,
        onCancelCallback: onContinue,
        body: (
          <Text color="gray.500">
            <Trans
              i18nKey="LastExitedAbnormallyDialog.dialog.content"
              components={{
                community: (
                  <Link
                    color={`${primaryColor}.500`}
                    onClick={() =>
                      openUrl(t("HelpSettingsPage.top.settings.UserGroup.url"))
                    }
                  />
                ),
                github: (
                  <Link
                    color={`${primaryColor}.500`}
                    onClick={() =>
                      openUrl("https://gitlab.com/Supaio/saumcl/-/issues")
                    }
                  />
                ),
              }}
            />
          </Text>
        ),
        footerLeft: (
          <HStack>
            <LuScrollText />
            <Button
              variant="link"
              colorScheme={primaryColor}
              onClick={async () => {
                const _appLogDir = await appLogDir();
                const launcherLogDir = await join(_appLogDir, "launcher");
                await openPath(launcherLogDir);
              }}
            >
              {t("LastExitedAbnormallyDialog.dialog.viewLog")}
            </Button>
          </HStack>
        ),
      });
    },
    [openGenericConfirmDialog, primaryColor]
  );

  useEffect(() => {
    if (config.mocked || isStandAlone || isStartupFlowStarted.current) return;
    isStartupFlowStarted.current = true;

    // update `last_run_exited_normally` to false, will be updated when this run ends with normal exit.
    update("lastRunExitedNormally", false);

    const handleStartup = async () => {
      if (!config.basicInfo.isExePathAvailable) {
        await new Promise<void>((resolve) => {
          openUnavailableExePathDialog(resolve);
        });
      }

      if (!config.lastRunExitedNormally) {
        await new Promise<void>((resolve) => {
          openLastExitedAbnormallyDialog(resolve);
        });
      }

      // update run count, conditionally show some modals.
      if (!config.runCount) {
        setTimeout(() => {
          onWelcomeAndTermsModalOpen();
        }, 300); // some delay to avoid sudden popup
      } else {
        let newCount = config.runCount + 1;
        if (newCount === 10) {
          setTimeout(() => {
            onStarUsModalOpen();
          }, 300);
        }
        update("runCount", newCount);
      }
    };

    handleStartup();
  }, [
    config.mocked,
    config.runCount,
    config.lastRunExitedNormally,
    config.basicInfo.isExePathAvailable,
    isStandAlone,
    openLastExitedAbnormallyDialog,
    openUnavailableExePathDialog,
    onWelcomeAndTermsModalOpen,
    onStarUsModalOpen,
    update,
  ]);

  useEffect(() => {
    if (
      config.mocked ||
      config.runCount <= 0 ||
      isStandAlone ||
      isWelcomeAndTermsModalOpen ||
      isStarUsModalOpen ||
      isGuidedTourOpen ||
      Object.values(modalStates).some((modal) => modal.isOpen) ||
      !newerVersion.version ||
      notifiedVersion.current === newerVersion.version
    ) {
      return;
    }
    const timer = setTimeout(() => {
      notifiedVersion.current = newerVersion.version;
      openSharedModal("notify-new-version", { newVersion: newerVersion });
    }, 500);
    return () => clearTimeout(timer);
  }, [
    config.mocked,
    config.runCount,
    isStandAlone,
    isWelcomeAndTermsModalOpen,
    isStarUsModalOpen,
    isGuidedTourOpen,
    modalStates,
    newerVersion,
    openSharedModal,
  ]);

  // construct background img src url from config.
  useEffect(() => {
    const constructBgImgSrc = async () => {
      const bgKey = config.appearance.background.choice;
      if (bgKey.startsWith("%built-in:")) {
        setBgImgSrc("/images/backgrounds/SAU-Xi-Marx.png");
      } else {
        const _appDataDir = await appDataDir();
        setBgImgSrc(
          convertFileSrc(`${_appDataDir}/UserContent/Backgrounds/${bgKey}`) +
            `?t=${Date.now()}`
        );
      }
    };

    constructBgImgSrc();
  }, [colorMode, config.appearance.background.choice]);

  // update font family to body CSS by config.
  useEffect(() => {
    const body = document.body;
    const fontFamily = config.appearance.font.fontFamily;

    if (fontFamily !== "%built-in") {
      body.setAttribute("use-custom-font", "true");
      body.style.setProperty("--custom-global-font-family", fontFamily);
    } else {
      body.removeAttribute("use-custom-font");
      body.style.removeProperty("--custom-global-font-family");
    }
  }, [config.appearance.font.fontFamily]);

  // update font size to body CSS by config.
  useEffect(() => {
    const root = document.documentElement;
    const body = document.body;
    const prevMd =
      parseFloat(
        getComputedStyle(root).getPropertyValue("--chakra-fontSizes-md")
      ) || 1;
    const ratio =
      Math.min(115, Math.max(85, config.appearance.font.fontSize)) /
      100 /
      prevMd;

    const computedStyle = getComputedStyle(root);
    for (let i = 0; i < computedStyle.length; i++) {
      const key = computedStyle[i];
      if (key.startsWith("--chakra-fontSizes-")) {
        const originalValue =
          parseFloat(computedStyle.getPropertyValue(key)) || 1;
        body.style.setProperty(key, `${originalValue * ratio}rem`, "important");
      }
    }
  }, [config.appearance.font.fontSize]);

  const getGlobalExtraStyle = (config: any) => {
    const isInvertColors = config.appearance.accessibility.invertColors;
    const enhanceContrast = config.appearance.accessibility.enhanceContrast;

    const filters = [];
    if (isInvertColors) filters.push("invert(1)");
    if (enhanceContrast) filters.push("contrast(1.2)");

    return {
      filter: filters.length > 0 ? filters.join(" ") : "none",
    };
  };

  const standaloneBgColor = useColorModeValue(
    "white",
    "var(--chakra-colors-gray-900)"
  );

  const linuxBorderStyle = {
    border: "0.5px solid",
    borderColor: "gray.500",
    borderRadius: "lg",
  };

  if (isPausedPage) return null;

  if (isStandAlone) {
    return (
      <Flex
        direction="column"
        h="100vh"
        overflow="hidden"
        {...(config.basicInfo.osType === "linux" && linuxBorderStyle)}
        style={{
          ...getGlobalExtraStyle(config),
          backgroundColor: standaloneBgColor,
        }}
      >
        <WindowTitlebar />
        <Box flex="1" minH={0} overflow="auto">
          {children}
        </Box>
        {isDev && <DevToolbar />}
      </Flex>
    );
  }

  if (config.mocked)
    return (
      <Center h="100vh" style={getGlobalExtraStyle(config)}>
        <BeatLoader size={16} color="gray" />
      </Center>
    );

  const main = (
    <Flex
      direction="column"
      h="100vh"
      bgImg={`url('${bgImgSrc}')`}
      bgSize="cover"
      bgPosition="center"
      bgRepeat="no-repeat"
      bgColor={isDarkenBg ? "rgba(0,0,0,0.45)" : "transparent"}
      bgBlendMode={isDarkenBg ? "darken" : "normal"}
      {...(config.basicInfo.osType === "linux" && linuxBorderStyle)}
      overflow="hidden"
      style={getGlobalExtraStyle(config)}
    >
      <WindowTitlebar
        onDropCow={() => setCowDropRequest((request) => request + 1)}
        isCowDropDisabled={isCowDropDisabled}
        hasCows={cowCount > 0}
        grayCowCount={grayCowCount}
      />
      <AnnouncementBanner />
      <Box position="relative" display="flex" flex="1" flexDir="row" minH={0}>
        <FileDnDProvider>
          <MainLayoutFileDnD />
          <ApplicationFrame>
            <Flex
              direction="column"
              flex="1"
              minW={0}
              minH={0}
              overflow="hidden"
            >
              {router.pathname === "/launch" ? (
                <>{children}</>
              ) : (
                <AdvancedCard
                  level="back"
                  flex="1"
                  overflow={
                    config.appearance.theme.launchInterface === "b" &&
                    /^\/(settings|instances|discover|accounts)(\/|$)/.test(
                      router.pathname
                    )
                      ? "hidden"
                      : "auto"
                  }
                  m={config.appearance.theme.launchInterface === "b" ? 0 : 4}
                  data-b-page={
                    config.appearance.theme.launchInterface === "b"
                      ? "true"
                      : undefined
                  }
                >
                  {children}
                </AdvancedCard>
              )}
            </Flex>
          </ApplicationFrame>

          <WelcomeAndTermsModal
            isOpen={isWelcomeAndTermsModalOpen}
            onClose={onWelcomeAndTermsModalClose}
          />
          <StarUsModal
            isOpen={isStarUsModalOpen}
            onClose={onStarUsModalClose}
          />

          {isDev && <DevToolbar />}
        </FileDnDProvider>
        <CowDropGame dropRequest={cowDropRequest} />
      </Box>
    </Flex>
  );
  return <CampusProvider>{main}</CampusProvider>;
};

// Support modpack and extension import by DnD on the whole main-layout level.
const MainLayoutFileDnD = () => {
  const { openSharedModal } = useSharedModals();
  const { handleAddExtension } = useExtensionHost();

  useFileDnD({
    extensions: ["zip", "mrpack"],
    titleKey: "MainLayout.fileDnD.title",
    descKey: "MainLayout.fileDnD.desc",
    icon: LuPackagePlus,
    onDrop: async ([path]) => {
      if (!path) return;
      openSharedModal("import-modpack", { path });
    },
  });

  useFileDnD(
    launcherFeatures.extensions
      ? {
          extensions: ["sjmclx"],
          titleKey: "ExtensionSettingsPage.fileDnD.title",
          descKey: "ExtensionSettingsPage.fileDnD.desc",
          icon: LuGrid2X2Plus,
          onDrop: async ([path]) => {
            if (!path) return;
            await handleAddExtension(path);
          },
        }
      : []
  );

  return null;
};

export default MainLayout;
