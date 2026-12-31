import {
  Button,
  Flex,
  HStack,
  Modal,
  ModalBody,
  ModalCloseButton,
  ModalContent,
  ModalHeader,
  ModalOverlay,
  ModalProps,
  Text,
} from "@chakra-ui/react";
import { open } from "@tauri-apps/plugin-dialog";
import { useTranslation } from "react-i18next";
import ResourceDownloader from "@/components/resource-downloader";
import { useSharedModals } from "@/contexts/shared-modal";
import { useToast } from "@/contexts/toast";
import { OtherResourceSource, OtherResourceType } from "@/enums/resource";

interface DownloadModpackModalProps extends Omit<ModalProps, "children"> {
  initialSearchQuery?: string;
  initialDownloadSource?: OtherResourceSource;
  upgradeInstanceId?: string;
}

export const DownloadModpackModal: React.FC<DownloadModpackModalProps> = ({
  initialSearchQuery = "",
  initialDownloadSource = OtherResourceSource.Modrinth,
  upgradeInstanceId,
  ...modalProps
}) => {
  const { t } = useTranslation();
  const { openSharedModal } = useSharedModals();
  const toast = useToast();

  const handleChooseArchive = async () => {
    try {
      const path = await open({
        multiple: false,
        filters: [
          {
            name: t("ModpackUpgrade.archiveType"),
            extensions: ["zip", "mrpack"],
          },
        ],
      });
      if (typeof path === "string") {
        modalProps.onClose();
        openSharedModal("import-modpack", { path, upgradeInstanceId });
      }
    } catch (error) {
      toast({ title: t("ModpackUpgrade.openFailed"), status: "error" });
      logger.error("Could not open modpack file picker:", error);
    }
  };

  return (
    <Modal
      scrollBehavior="inside"
      size={{ base: "2xl", lg: "3xl", xl: "4xl" }}
      returnFocusOnClose={false}
      {...modalProps}
    >
      <ModalOverlay />
      <ModalContent h="100%">
        <ModalHeader>
          <HStack w="100%" justify="flex-start" align="center">
            <Text>
              {t(
                upgradeInstanceId
                  ? "ModpackUpgrade.title"
                  : "DownloadModpackModal.header.title"
              )}
            </Text>
          </HStack>
        </ModalHeader>
        <ModalCloseButton />
        <Flex flexGrow="1" flexDir="column">
          <ModalBody>
            {upgradeInstanceId && (
              <Button
                size="sm"
                variant="outline"
                mb={3}
                onClick={handleChooseArchive}
              >
                {t("ModpackUpgrade.chooseArchive")}
              </Button>
            )}
            <ResourceDownloader
              resourceType={OtherResourceType.ModPack}
              initialSearchQuery={initialSearchQuery}
              initialDownloadSource={initialDownloadSource}
              upgradeInstanceId={upgradeInstanceId}
            />
          </ModalBody>
        </Flex>
      </ModalContent>
    </Modal>
  );
};

export default DownloadModpackModal;
