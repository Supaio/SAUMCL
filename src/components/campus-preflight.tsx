import {
  Badge,
  Box,
  Button,
  HStack,
  Modal,
  ModalBody,
  ModalCloseButton,
  ModalContent,
  ModalFooter,
  ModalHeader,
  ModalOverlay,
  Progress,
  Text,
  VStack,
} from "@chakra-ui/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { LuListChecks } from "react-icons/lu";
import type {
  CampusCheckProgress,
  CampusCheckReport,
  CampusDraft,
} from "@/models/maintenance";
import { MaintenanceService } from "@/services/maintenance";
import { campusPackFiles } from "@/utils/campus-publishing";
import { hasLocalFiles } from "@/utils/home-servers";

interface Props {
  draft: CampusDraft;
  busy: boolean;
  setBusy: (value: boolean) => void;
  passed: boolean;
  onChecked: (draft?: CampusDraft) => void;
  open: boolean;
  setOpen: (value: boolean) => void;
  onReview?: () => void;
}

export default function CampusPreflight({
  draft,
  busy,
  setBusy,
  passed,
  onChecked,
  open,
  setOpen,
  onReview,
}: Props) {
  const { t } = useTranslation();
  const [result, setResult] = useState<{
    draft: CampusDraft;
    report: CampusCheckReport;
  }>();
  const [progress, setProgress] = useState<CampusCheckProgress>();
  const [running, setRunning] = useState(false);
  const [stopping, setStopping] = useState(false);
  const report =
    result && campusPackFiles(result.draft) === campusPackFiles(draft)
      ? result.report
      : undefined;
  const failed = !!report?.issues.length;
  const label = (key: string) => t("CampusPack.check." + key);
  const issueText = (reason: string) =>
    t("CampusPack.check.errors." + reason, {
      defaultValue: t("MaintenanceSettingsPage.errors." + reason, {
        defaultValue: t("MaintenanceSettingsPage.errors.unknown"),
      }),
    });
  const handleCheck = async () => {
    if (busy || running) return;
    onChecked(undefined);
    setRunning(true);
    setBusy(true);
    setStopping(false);
    setResult(undefined);
    setProgress(undefined);
    try {
      const report = await MaintenanceService.checkDraft(draft, setProgress);
      setResult({ draft, report });
      if (!report.issues.length) onChecked(draft);
    } catch (reason) {
      if (reason !== "CANCELLED") {
        setResult({
          draft,
          report: {
            checked: 0,
            issues: [
              {
                name: draft.client?.name || t("CampusPack.base"),
                reason: String(reason),
              },
            ],
          },
        });
      }
    } finally {
      setRunning(false);
      setStopping(false);
      setBusy(false);
    }
  };
  const handleCancel = async () => {
    if (stopping || !progress) return;
    setStopping(true);
    try {
      await MaintenanceService.cancelCheck();
    } catch {
      setStopping(false);
    }
  };
  const summary = failed
    ? t("CampusPack.check.failed", { total: report?.issues.length })
    : passed
      ? t("CampusPack.check.passed", { total: report?.checked })
      : label(report ? "expired" : "pending");
  return (
    <>
      <HStack justify="space-between" flexWrap="wrap" gap={2}>
        <Button
          id="campus-check"
          size="sm"
          variant="ghost"
          leftIcon={<LuListChecks />}
          onClick={() => setOpen(true)}
          isDisabled={busy}
        >
          {label("title")}
        </Button>
        <Badge
          colorScheme={failed ? "orange" : passed ? "green" : "gray"}
          textTransform="none"
        >
          {running ? label("checking") : summary}
        </Badge>
      </HStack>
      <Modal
        isOpen={open}
        onClose={() => !running && setOpen(false)}
        isCentered
        closeOnEsc={!running}
        closeOnOverlayClick={!running}
        scrollBehavior="inside"
        size="lg"
      >
        <ModalOverlay />
        <ModalContent id="campus-check-dialog" maxH="85vh">
          <ModalHeader fontSize="md" pr={10}>
            {label("title")}
          </ModalHeader>
          <ModalCloseButton isDisabled={running} />
          <ModalBody>
            <VStack align="stretch" spacing={3} fontSize="sm">
              <Text fontWeight="medium" overflowWrap="anywhere">
                {[
                  draft.client?.name || t("CampusPack.base"),
                  draft.modpackVersion,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </Text>
              {running ? (
                <Box role="status">
                  <HStack justify="space-between" mb={2}>
                    <Text>
                      {label(progress?.total ? "checking" : "reading")}
                    </Text>
                    {!!progress?.total && (
                      <Text>
                        {progress.checked} / {progress.total}
                      </Text>
                    )}
                  </HStack>
                  <Progress
                    size="sm"
                    borderRadius="full"
                    isIndeterminate={!progress?.total}
                    max={progress?.total || 1}
                    value={progress?.checked || 0}
                  />
                </Box>
              ) : (
                <>
                  {report && (
                    <Text role="status" fontWeight="semibold">
                      {summary}
                    </Text>
                  )}
                  {report?.issues.map((issue, index) => (
                    <Box key={index} borderTopWidth="1px" pt={2}>
                      <Text fontWeight="medium" overflowWrap="anywhere">
                        {issue.name}
                      </Text>
                      <Text className="secondary-text">
                        {issueText(issue.reason)}
                      </Text>
                    </Box>
                  ))}
                  {!passed && (
                    <Text className="secondary-text">{label("notice")}</Text>
                  )}
                  {hasLocalFiles(draft) && (
                    <Text>{t("CampusPack.localOnly")}</Text>
                  )}
                </>
              )}
            </VStack>
          </ModalBody>
          <ModalFooter gap={2} flexWrap="wrap">
            {running ? (
              <Button
                size="sm"
                isDisabled={!progress || stopping}
                onClick={() => void handleCancel()}
              >
                {t("General.cancel")}
              </Button>
            ) : (
              <>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => setOpen(false)}
                >
                  {t("General.close")}
                </Button>
                <Button
                  id="campus-check-start"
                  size="sm"
                  colorScheme="blue"
                  variant={passed && onReview ? "outline" : "solid"}
                  isDisabled={busy}
                  onClick={() => void handleCheck()}
                >
                  {label(report ? "retry" : "start")}
                </Button>
                {passed && onReview && (
                  <Button
                    id="campus-check-review"
                    colorScheme="blue"
                    size="sm"
                    isDisabled={busy}
                    onClick={() => {
                      setOpen(false);
                      onReview();
                    }}
                  >
                    {label("review")}
                  </Button>
                )}
              </>
            )}
          </ModalFooter>
        </ModalContent>
      </Modal>
    </>
  );
}
