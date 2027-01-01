import {
  Badge,
  Box,
  Button,
  Checkbox,
  Divider,
  HStack,
  Icon,
  Modal,
  ModalBody,
  ModalCloseButton,
  ModalContent,
  ModalFooter,
  ModalHeader,
  ModalOverlay,
  Text,
  VStack,
} from "@chakra-ui/react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { LuCloudUpload } from "react-icons/lu";
import CampusPreflight from "@/components/campus-preflight";
import { useCampus } from "@/contexts/campus";
import { useLauncherConfig } from "@/contexts/config";
import { useSharedModals } from "@/contexts/shared-modal";
import { useToast } from "@/contexts/toast";
import type {
  CampusDraft,
  CampusPublisherStatus,
  PublishedCampusDraft,
} from "@/models/maintenance";
import { MaintenanceService } from "@/services/maintenance";
import {
  type CampusSection,
  campusChanges,
  campusPackFiles,
  campusPublication,
} from "@/utils/campus-publishing";
import {
  campusModSource,
  hasCampusPack,
  hasLocalFiles,
} from "@/utils/home-servers";

type Review = PublishedCampusDraft & {
  action: "publish" | "load" | "previous";
  sections: CampusSection[];
  selected: CampusSection[];
};

interface Props {
  accountName: string;
  draft: CampusDraft;
  busy: boolean;
  setBusy: (busy: boolean) => void;
  dirty: boolean;
  onSave: () => void;
  onDraftSaved: () => void;
  onLoad: (profile: CampusDraft) => void;
}

const CampusPublisher = ({
  accountName,
  draft,
  busy,
  setBusy,
  dirty,
  onSave,
  onDraftSaved,
  onLoad,
}: Props) => {
  const { t } = useTranslation();
  const { preview } = useCampus();
  const { config } = useLauncherConfig();
  const color = config.appearance.theme.primaryColor;
  const toast = useToast();
  const { openGenericConfirmDialog } = useSharedModals();
  const [publisher, setPublisher] = useState<CampusPublisherStatus>();
  const [review, setReview] = useState<Review>();
  const [checked, setChecked] = useState<CampusDraft>();
  const [checkOpen, setCheckOpen] = useState(false);
  const hasPack = hasCampusPack(draft);
  useEffect(() => {
    if (!checked) return;
    if (!hasPack) {
      setChecked(undefined);
      return;
    }
    const timeout = setTimeout(() => setChecked(undefined), 600_000);
    return () => clearTimeout(timeout);
  }, [checked, hasPack]);
  const [loadFailed, setLoadFailed] = useState(false);
  const label = (key: string) => t(`MaintenanceSettingsPage.publishing.${key}`);
  const publisherId = publisher?.publisherId;
  const target = publisher?.projectId;
  const project = label("project");
  const publishing = review?.action === "publish";
  const { profile: candidate, fields } = review
    ? campusPublication(review.profile, draft, review.selected)
    : { profile: draft, fields: [] };
  const partial = !!review && review.selected.length < review.sections.length;
  const packChanged = publishing && review.selected.includes("pack");
  const hasForgeExtras =
    packChanged &&
    candidate.client?.extraMods.some(
      (mod) => campusModSource(mod.url, mod.fileName) === "CurseForge"
    );
  const passed =
    !!checked && campusPackFiles(checked) === campusPackFiles(draft);
  const needsCheck =
    packChanged &&
    hasCampusPack(candidate) &&
    campusPackFiles(candidate) !== campusPackFiles(review.profile) &&
    !passed;
  const handleStatus = () => {
    setLoadFailed(false);
    void MaintenanceService.retrievePublisher()
      .then(setPublisher)
      .catch(() => setLoadFailed(true));
  };

  useEffect(() => {
    handleStatus();
  }, []);

  const handleFailure = (error: unknown, publishing = false) => {
    if (error === "unauthorized") {
      setPublisher(undefined);
      setLoadFailed(true);
    }
    const reason =
      publishing && hasForgeExtras && error === "invalidDraft"
        ? "forgeRejected"
        : String(error);
    const message = t(`MaintenanceSettingsPage.publishing.status.${reason}`, {
      defaultValue: label("status.requestFailed"),
    });
    if (!publishing) {
      toast({ title: message, status: "error" });
      return;
    }
    openGenericConfirmDialog({
      title: label("failed"),
      body: (
        <VStack align="stretch" spacing={2}>
          <Text>{message}</Text>
          <Text>{label("contact")}</Text>
        </VStack>
      ),
      btnOK: t("General.close"),
      btnCancel: "",
      isAlert: true,
    });
  };

  const handleCopy = async (copyId: boolean) => {
    if (!publisher) return;
    try {
      await writeText(copyId ? publisher.publisherId : publisher.configUrl);
      toast({
        title: copyId
          ? label("idCopied")
          : t("MaintenanceSettingsPage.configUrlCopied"),
        status: "success",
      });
    } catch {
      toast({ title: t("HomeServersCard.copyFailed"), status: "error" });
    }
  };

  const handleExitPreview = async () => {
    if (busy) return;
    setBusy(true);
    try {
      await MaintenanceService.applyPreview(null);
      toast({ title: label("previewCleared"), status: "success" });
    } catch {
      toast({ title: label("previewClearFailed"), status: "error" });
    } finally {
      setBusy(false);
    }
  };

  const handleReview = async (action: Review["action"]) => {
    if (!target || busy || !publisherId) return;
    setBusy(true);
    try {
      const current =
        action === "previous"
          ? await MaintenanceService.retrievePreviousDraft()
          : await MaintenanceService.retrievePublishedDraft();
      if (!current) {
        toast({ title: label("noPrevious"), status: "info" });
        return;
      }
      const sections = campusChanges(current.profile, draft);
      const available = sections.filter(
        (section) => section !== "pack" || !hasLocalFiles(draft)
      );
      // A stale draft can differ from the live server in several sections.
      // Require an explicit choice before publishing any of them together.
      const selected =
        action !== "publish"
          ? sections
          : available.length === 1
            ? available
            : [];
      setReview({ ...current, action, sections, selected });
    } catch (error) {
      handleFailure(error, action === "publish");
    } finally {
      setBusy(false);
    }
  };

  const handleConfirm = async () => {
    if (!review || busy) return;
    if (review.action !== "publish") {
      onLoad(review.profile);
      setReview(undefined);
      return;
    }
    if (!publisherId || !target || !fields.length || hasLocalFiles(candidate))
      return;
    if (needsCheck) {
      setCheckOpen(true);
      return;
    }
    setBusy(true);
    try {
      const result = await MaintenanceService.publishDraft(
        candidate,
        review.revision,
        publisherId,
        !partial
      );
      if (result.draftSaved) onDraftSaved();
      const warnings = [
        !partial && !result.draftSaved && label("draftSaveFailed"),
        !result.previewCleared && label("previewClearFailed"),
      ].filter(Boolean);
      toast({
        title: label(`status.${result.status}`),
        description: warnings.length
          ? warnings.join(" ")
          : partial
            ? review.selected
                .map((section) => label(`sections.${section}`))
                .join(" · ")
            : undefined,
        status: warnings.length ? "warning" : "success",
      });
    } catch (error) {
      if (error === "checkRequired") setChecked(undefined);
      handleFailure(error, true);
    } finally {
      setReview(undefined);
      setBusy(false);
    }
  };

  const display = (
    key: keyof CampusDraft,
    value: CampusDraft[keyof CampusDraft]
  ) => {
    if (key === "client" && typeof value === "object" && value) {
      return [
        value.name,
        t("CampusPack.count", {
          base: value.includedMods.length,
          extra: value.extraMods.length,
        }),
        value.preload ? t("CampusPack.preload") : t("CampusPack.preloadOff"),
        ...value.extraMods.map((item) => {
          const source = campusModSource(item.url, item.fileName);
          return source ? `${item.fileName} · ${source}` : item.fileName;
        }),
      ]
        .filter(Boolean)
        .join("\n");
    }
    if (key === "roundState")
      return t(`MaintenanceSettingsPage.roundStates.${value}`);
    if (key === "maintenance") return label(value ? "maintenance" : "normal");
    return value === "" || value == null ? label("empty") : String(value);
  };
  return (
    <>
      <Divider />
      <VStack align="stretch" spacing={2} id="campus-publisher">
        <HStack justify="space-between" flexWrap="wrap" gap={2}>
          <HStack flexWrap="wrap">
            <Icon as={LuCloudUpload} color={`${color}.500`} />
            <Text fontSize="sm" fontWeight="semibold">
              {label("channel")}
            </Text>
            {publisher && (
              <Badge colorScheme={target ? color : "gray"}>
                {target ? accountName : label("pending")}
              </Badge>
            )}
          </HStack>
          {loadFailed ? (
            <Button size="xs" variant="outline" onClick={handleStatus}>
              {t("MaintenanceSettingsPage.retry")}
            </Button>
          ) : (
            publisher && (
              <Button
                size="xs"
                variant="outline"
                onClick={() => void handleCopy(true)}
              >
                {label("copyId")}
              </Button>
            )
          )}
        </HStack>
        {publisher && (
          <>
            {!target && (
              <Text fontSize="sm" className="secondary-text" aria-live="polite">
                {label("unconfigured")}
              </Text>
            )}
            <Box as="details" fontSize="xs">
              <Box
                as="summary"
                cursor="pointer"
                w="fit-content"
                color={`${color}.500`}
              >
                {label("details")}
              </Box>
              <VStack align="stretch" spacing={2} pt={2}>
                <Text>{label("idHint")}</Text>
                <Text fontWeight="semibold">
                  {target
                    ? t("MaintenanceSettingsPage.playerConfigUrl")
                    : label("legacy")}
                </Text>
                <Text userSelect="text" overflowWrap="anywhere">
                  {publisher.configUrl}
                </Text>
                <Button
                  size="xs"
                  variant="outline"
                  alignSelf="flex-start"
                  onClick={() => void handleCopy(false)}
                >
                  {t("MaintenanceSettingsPage.copyConfigUrl")}
                </Button>
              </VStack>
            </Box>
          </>
        )}
        {loadFailed && (
          <Text fontSize="sm">{label("status.unauthorized")}</Text>
        )}
        {hasLocalFiles(draft) && (
          <Text fontSize="sm" className="secondary-text">
            {t("CampusPack.localOnly")}
          </Text>
        )}
        {hasPack && (
          <CampusPreflight
            draft={packChanged ? candidate : draft}
            busy={busy}
            setBusy={setBusy}
            passed={passed}
            onChecked={setChecked}
            open={checkOpen}
            setOpen={setCheckOpen}
            onReview={
              target && publisherId && !hasLocalFiles(draft)
                ? () => {
                    if (!review) void handleReview("publish");
                  }
                : undefined
            }
          />
        )}
        <HStack justify="space-between" flexWrap="wrap" gap={2}>
          <HStack flexWrap="wrap">
            {dirty && (
              <Text fontSize="xs" className="secondary-text" aria-live="polite">
                {t("MaintenanceSettingsPage.unsaved")}
              </Text>
            )}
            {preview && (
              <Button
                id="campus-exit-preview"
                size="xs"
                variant="link"
                colorScheme={color}
                isDisabled={busy}
                onClick={handleExitPreview}
              >
                {label("exitPreview")}
              </Button>
            )}
          </HStack>
          <HStack flexWrap="wrap">
            {target && (
              <>
                <Button
                  id="campus-read-published"
                  size="sm"
                  variant="ghost"
                  isDisabled={busy}
                  onClick={() => void handleReview("load")}
                >
                  {label("load")}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  isDisabled={busy}
                  onClick={() => void handleReview("previous")}
                >
                  {label("previous")}
                </Button>
              </>
            )}
            <Button
              size="sm"
              colorScheme={color}
              isDisabled={busy}
              onClick={onSave}
            >
              {t("MaintenanceSettingsPage.saveAndPreview")}
            </Button>
            <Button
              id="campus-publish"
              size="sm"
              variant="outline"
              isDisabled={busy || !target || !publisherId}
              onClick={() => void handleReview("publish")}
            >
              {label("title")}
            </Button>
          </HStack>
        </HStack>
      </VStack>
      {review && !checkOpen && (
        <Modal
          isOpen
          onClose={() => setReview(undefined)}
          closeOnEsc={!busy}
          closeOnOverlayClick={!busy}
          isCentered
          scrollBehavior="inside"
          size="xl"
        >
          <ModalOverlay />
          <ModalContent data-campus-review={review.action} maxH="90vh">
            <ModalHeader>
              {label(publishing ? "review" : review.action)}
            </ModalHeader>
            <ModalCloseButton isDisabled={busy} />
            <ModalBody>
              <VStack align="stretch" fontSize="sm" spacing={3}>
                <Text fontWeight="semibold">
                  {publishing && `${accountName} · `}
                  {project}
                </Text>
                {publishing && review.sections.length > 0 && (
                  <VStack align="stretch" spacing={2}>
                    <HStack flexWrap="wrap" gap={4}>
                      {review.sections.map((section) => (
                        <Checkbox
                          key={section}
                          id={`campus-scope-${section}`}
                          size="sm"
                          colorScheme={color}
                          isChecked={review.selected.includes(section)}
                          isDisabled={
                            busy || (section === "pack" && hasLocalFiles(draft))
                          }
                          onChange={(event) => {
                            const selected = event.target.checked
                              ? [...review.selected, section]
                              : review.selected.filter(
                                  (item) => item !== section
                                );
                            setReview({ ...review, selected });
                          }}
                        >
                          {label(`sections.${section}`)}
                        </Checkbox>
                      ))}
                    </HStack>
                    {review.sections.length > 1 && (
                      <Text className="secondary-text">
                        {label("selection")}
                      </Text>
                    )}
                    {review.sections.includes("pack") &&
                      hasLocalFiles(draft) && (
                        <Text>{t("CampusPack.localOnly")}</Text>
                      )}
                  </VStack>
                )}
                {!review.sections.length && (
                  <Text>
                    {label(
                      review.action === "previous"
                        ? "previousMatches"
                        : "status.unchanged"
                    )}
                  </Text>
                )}
                {fields.length > 0 && (
                  <Text>
                    {label(publishing ? "description" : "loadDescription")}
                  </Text>
                )}
                {packChanged &&
                  hasCampusPack(review.profile) &&
                  !hasCampusPack(candidate) && (
                    <Text fontWeight="medium">{label("removePack")}</Text>
                  )}
                {publishing && fields.length > 0 && hasForgeExtras && (
                  <Text fontWeight="medium">{label("forgeCompatibility")}</Text>
                )}
                {fields.length > 0 && (
                  <Box
                    display="grid"
                    gridTemplateColumns="repeat(2,minmax(0,1fr))"
                    gap={2}
                    overflowWrap="anywhere"
                  >
                    <Text fontWeight="semibold">
                      {label(
                        review.action === "previous"
                          ? "previousRevision"
                          : "online"
                      )}
                    </Text>
                    <Text fontWeight="semibold">{label("local")}</Text>
                    {fields.map((field) => (
                      <Box display="contents" key={field}>
                        <Text
                          gridColumn="1 / -1"
                          fontSize="xs"
                          className="secondary-text"
                          pt={1}
                          borderTopWidth="1px"
                        >
                          {t(`MaintenanceSettingsPage.fields.${field}`)}
                        </Text>
                        <Text whiteSpace="pre-wrap">
                          {display(field, review.profile[field])}
                        </Text>
                        <Text whiteSpace="pre-wrap">
                          {display(field, candidate[field])}
                        </Text>
                      </Box>
                    ))}
                  </Box>
                )}
              </VStack>
            </ModalBody>
            <ModalFooter gap={2}>
              <Button
                size="sm"
                variant="ghost"
                isDisabled={busy}
                onClick={() => setReview(undefined)}
              >
                {t(review.sections.length ? "General.cancel" : "General.close")}
              </Button>
              {review.sections.length > 0 && (
                <Button
                  id="campus-confirm"
                  size="sm"
                  isDisabled={
                    !fields.length || (publishing && hasLocalFiles(candidate))
                  }
                  isLoading={busy}
                  colorScheme={color}
                  onClick={handleConfirm}
                >
                  {publishing && needsCheck
                    ? label("checkPack")
                    : label(publishing ? "confirm" : "useOnline")}
                </Button>
              )}
            </ModalFooter>
          </ModalContent>
        </Modal>
      )}
    </>
  );
};

export default CampusPublisher;
