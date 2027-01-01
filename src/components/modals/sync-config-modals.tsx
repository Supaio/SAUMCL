import {
  Button,
  FormControl,
  FormHelperText,
  FormLabel,
  HStack,
  Modal,
  ModalBody,
  ModalCloseButton,
  ModalContent,
  ModalFooter,
  ModalHeader,
  ModalOverlay,
  ModalProps,
  PinInput,
  PinInputField,
  Text,
  VStack,
} from "@chakra-ui/react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useLauncherConfig } from "@/contexts/config";
import { useToast } from "@/contexts/toast";
import type { PortableLauncherSettings } from "@/models/config";
import { ConfigService } from "@/services/config";
import { copyText } from "@/utils/copy";

interface SyncConfigModalProps extends Omit<ModalProps, "children"> {}

const settingsFilters = [{ name: "JSON", extensions: ["json"] }];

export const SyncConfigExportModal = (modalProps: SyncConfigModalProps) => {
  const { t } = useTranslation();
  const toast = useToast();
  const { config } = useLauncherConfig();
  const [token, setToken] = useState<string>();
  const [busy, setBusy] = useState<"cloud" | "file">();
  const showError = (title: string, description?: string) =>
    toast({ title, description, status: "error" });

  const handleClose = () => {
    setToken(undefined);
    modalProps.onClose();
  };

  const handleGenerateCode = async () => {
    setBusy("cloud");
    setToken(undefined);
    try {
      const response = await ConfigService.exportLauncherConfig();
      if (response.status === "success") {
        setToken(response.data);
      } else {
        showError(response.message, response.details);
      }
    } finally {
      setBusy(undefined);
    }
  };

  const handleSaveFile = async () => {
    setBusy("file");
    try {
      const path = await save({
        defaultPath: "SAUMCL-settings.json",
        filters: settingsFilters,
      });
      if (!path) return;
      const response = await ConfigService.exportLauncherConfigFile(path);
      if (response.status === "success") {
        toast({ title: response.message, status: "success" });
      } else {
        showError(response.message, response.details);
      }
    } catch {
      showError(t("SyncConfigExportModal.fileError"));
    } finally {
      setBusy(undefined);
    }
  };

  return (
    <Modal
      size={{ base: "md", lg: "lg", xl: "xl" }}
      returnFocusOnClose={false}
      {...modalProps}
      onClose={handleClose}
      closeOnEsc={!busy}
      closeOnOverlayClick={!busy}
    >
      <ModalOverlay />
      <ModalContent>
        <ModalHeader>{t("SyncConfigExportModal.header.title")}</ModalHeader>
        <ModalCloseButton isDisabled={!!busy} />
        <ModalBody>
          <VStack align="start" spacing={3}>
            <Text>{t("SyncConfigExportModal.cloudNotice")}</Text>
            {token && (
              <FormControl>
                <FormLabel>{t("SyncConfigExportModal.label.token")}</FormLabel>
                <Button
                  variant="outline"
                  onClick={() => copyText(token, { toast })}
                >
                  {token}
                </Button>
                <FormHelperText>
                  {t("SyncConfigExportModal.helper")}
                </FormHelperText>
              </FormControl>
            )}
          </VStack>
        </ModalBody>
        <ModalFooter gap={2}>
          <Button
            variant="outline"
            onClick={handleGenerateCode}
            isLoading={busy === "cloud"}
            isDisabled={!!busy}
          >
            {t("SyncConfigExportModal.generateCode")}
          </Button>
          <Button
            colorScheme={config.appearance.theme.primaryColor}
            onClick={handleSaveFile}
            isLoading={busy === "file"}
            isDisabled={!!busy}
          >
            {t("SyncConfigExportModal.saveFile")}
          </Button>
        </ModalFooter>
      </ModalContent>
    </Modal>
  );
};

export const SyncConfigImportModal = (modalProps: SyncConfigModalProps) => {
  const { t } = useTranslation();
  const toast = useToast();
  const { config, setConfig } = useLauncherConfig();
  const primaryColor = config.appearance.theme.primaryColor;
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState<"cloud" | "file" | "apply">();
  const [preview, setPreview] = useState<PortableLauncherSettings>();
  const showError = (title: string, description?: string) =>
    toast({ title, description, status: "error" });

  const handleClose = () => {
    setToken("");
    setPreview(undefined);
    modalProps.onClose();
  };

  const handleRead = async (source: "cloud" | "file") => {
    setBusy(source);
    try {
      const path =
        source === "file" ? await open({ filters: settingsFilters }) : null;
      if (source === "file" && typeof path !== "string") return;
      const response =
        typeof path === "string"
          ? await ConfigService.readLauncherConfigFile(path)
          : await ConfigService.importLauncherConfig(token);
      if (response.status === "success") {
        setPreview(response.data);
      } else {
        showError(response.message, response.details);
      }
    } catch {
      showError(t("SyncConfigImportModal.readError"));
    } finally {
      setBusy(undefined);
    }
  };

  const handleApply = async () => {
    if (!preview) return;
    setBusy("apply");
    try {
      const response = await ConfigService.applyLauncherConfigImport(preview);
      if (response.status === "success") {
        setConfig(response.data);
        toast({ title: response.message, status: "success" });
        handleClose();
      } else {
        showError(response.message, response.details);
      }
    } finally {
      setBusy(undefined);
    }
  };

  return (
    <Modal
      size={{ base: "md", lg: "lg", xl: "xl" }}
      returnFocusOnClose={false}
      {...modalProps}
      onClose={handleClose}
      closeOnEsc={!busy}
      closeOnOverlayClick={!busy}
    >
      <ModalOverlay />
      <ModalContent>
        <ModalHeader>{t("SyncConfigImportModal.header.title")}</ModalHeader>
        <ModalCloseButton isDisabled={!!busy} />
        <ModalBody>
          {preview ? (
            <VStack align="start" spacing={2}>
              <Text>{t("SyncConfigImportModal.overwrite")}</Text>
              {preview.appearance && (
                <Text>{t("SyncConfigImportModal.appearance")}</Text>
              )}
              {preview.general && (
                <Text>{t("SyncConfigImportModal.general")}</Text>
              )}
            </VStack>
          ) : (
            <FormControl>
              <FormLabel>{t("SyncConfigImportModal.label.token")}</FormLabel>
              <HStack>
                <PinInput
                  value={token}
                  onChange={setToken}
                  isDisabled={!!busy}
                  placeholder=""
                  focusBorderColor={`${primaryColor}.500`}
                >
                  {Array.from({ length: 6 }, (_, index) => (
                    <PinInputField key={index} />
                  ))}
                </PinInput>
              </HStack>
              <FormHelperText>
                {t("SyncConfigImportModal.helper")}
              </FormHelperText>
            </FormControl>
          )}
        </ModalBody>
        <ModalFooter gap={2}>
          {preview ? (
            <>
              <Button
                variant="ghost"
                isDisabled={!!busy}
                onClick={() => setPreview(undefined)}
              >
                {t("General.cancel")}
              </Button>
              <Button
                colorScheme={primaryColor}
                isLoading={busy === "apply"}
                onClick={handleApply}
              >
                {t("SyncConfigImportModal.apply")}
              </Button>
            </>
          ) : (
            <>
              <Button
                variant="outline"
                isLoading={busy === "cloud"}
                isDisabled={!!busy || !/^[0-9]{6}$/.test(token)}
                onClick={() => handleRead("cloud")}
              >
                {t("SyncConfigImportModal.previewCode")}
              </Button>
              <Button
                colorScheme={primaryColor}
                isLoading={busy === "file"}
                isDisabled={!!busy}
                onClick={() => handleRead("file")}
              >
                {t("SyncConfigImportModal.openFile")}
              </Button>
            </>
          )}
        </ModalFooter>
      </ModalContent>
    </Modal>
  );
};
