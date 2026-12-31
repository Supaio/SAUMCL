import { Button, HStack } from "@chakra-ui/react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { LuGamepad2, LuLoaderCircle } from "react-icons/lu";
import MinecraftGameMenu from "@/components/minecraft-game-menu";
import { Button as ShadcnButton } from "@/components/ui/button";
import { useLauncherConfig } from "@/contexts/config";
import { useCowDrop } from "@/contexts/cow-drop";
import { useToast } from "@/contexts/toast";
import { LaunchService } from "@/services/launch";

const BedrockLaunchButton = () => {
  const { config } = useLauncherConfig();
  const { isGameLaunchBlocked, canLaunchGame, clearCows } = useCowDrop();
  const { t } = useTranslation();
  const toast = useToast();
  const isWindows = config.basicInfo.osType === "windows";
  const [status, setStatus] = useState<
    "checking" | "installed" | "missing" | "error"
  >("checking");
  const [launching, setLaunching] = useState(false);

  useEffect(() => {
    if (!isWindows) return;
    let request = 0;
    const checkInstallation = async () => {
      const current = ++request;
      try {
        const installed = await LaunchService.isBedrockInstalled();
        if (current === request) setStatus(installed ? "installed" : "missing");
      } catch {
        if (current === request) setStatus("error");
      }
    };
    void checkInstallation();
    window.addEventListener("focus", checkInstallation);
    return () => {
      request++;
      window.removeEventListener("focus", checkInstallation);
    };
  }, [isWindows]);

  if (!isWindows) return null;

  const disabled = status !== "installed" || isGameLaunchBlocked || launching;
  const handleLaunch = async () => {
    if (disabled || !canLaunchGame()) return;
    setLaunching(true);
    try {
      await LaunchService.launchBedrock();
      clearCows();
    } catch (error) {
      if (error === "BEDROCK_NOT_INSTALLED") {
        setStatus("missing");
        return;
      }
      toast({
        id: "bedrock-launch-error",
        status: "error",
        title: t("LaunchPage.bedrock.failed"),
        description: t("LaunchPage.bedrock.retry"),
        duration: 6000,
      });
    } finally {
      setLaunching(false);
    }
  };

  const label = t(
    status === "missing"
      ? "LaunchPage.bedrock.missing"
      : status === "error"
        ? "LaunchPage.bedrock.detectionFailed"
        : "LaunchPage.bedrock.launch"
  );
  const title =
    status !== "installed"
      ? undefined
      : isGameLaunchBlocked
        ? t("CowDropGame.launchBlocked")
        : "Minecraft for Windows";
  const busy = status === "checking" || launching;

  const interfaceB = config.appearance.theme.launchInterface === "b";
  const bedrockButton = interfaceB ? (
    <ShadcnButton
      variant="outline"
      title={title}
      disabled={disabled}
      aria-busy={busy}
      onClick={handleLaunch}
    >
      {busy ? <LuLoaderCircle className="tw:animate-spin" /> : <LuGamepad2 />}
      {label}
    </ShadcnButton>
  ) : (
    <Button
      data-cow-obstacle
      size="sm"
      boxShadow="sm"
      title={title}
      leftIcon={<LuGamepad2 />}
      isDisabled={disabled}
      _disabled={{ bg: "gray.600", color: "gray.100", opacity: 0.9 }}
      isLoading={busy}
      onClick={handleLaunch}
    >
      {label}
    </Button>
  );

  return (
    <HStack
      className={interfaceB ? "sp-bedrock-button" : undefined}
      spacing={2}
    >
      {bedrockButton}
      <MinecraftGameMenu interfaceB={interfaceB} />
    </HStack>
  );
};

export default BedrockLaunchButton;
