import { Badge, Box, Button, HStack, Text, VStack } from "@chakra-ui/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  LuCheck,
  LuDownload,
  LuFileCheck2,
  LuHardDrive,
  LuRefreshCw,
} from "react-icons/lu";
import type {
  CampusDraft,
  HostingPreviewReport,
  HostingPreviewStep,
} from "@/models/maintenance";
import { MaintenanceService } from "@/services/maintenance";
import { formatByteSize } from "@/utils/string";

interface Props {
  draft: CampusDraft;
  busy: boolean;
  setBusy: (busy: boolean) => void;
}

export default function CampusHostingPreview({ draft, busy, setBusy }: Props) {
  const { t } = useTranslation();
  const [result, setResult] = useState<{
    draft: CampusDraft;
    report: HostingPreviewReport;
  }>();
  const [failure, setFailure] = useState<{
    draft: CampusDraft;
    step: HostingPreviewStep;
    code: string;
  }>();
  const [running, setRunning] = useState<HostingPreviewStep>();
  // A different draft must be checked again before it can use this report.
  const report = result?.draft === draft ? result.report : undefined;
  const error = failure?.draft === draft ? failure : undefined;
  const verified = report?.step === "download";
  const next =
    error?.step ??
    (report?.step === "check"
      ? "upload"
      : report?.step === "upload"
        ? "download"
        : "check");
  const handleStep = async (step: HostingPreviewStep) => {
    if (busy || running) return;
    setBusy(true);
    setRunning(step);
    setFailure(undefined);
    try {
      const report = await MaintenanceService.previewHosting(draft, step);
      setResult({ draft, report });
    } catch (reason) {
      setResult(undefined);
      setFailure({
        draft,
        step,
        code:
          reason === "PACK_HASH_MISMATCH"
            ? "HOST_HASH_MISMATCH"
            : String(reason),
      });
    } finally {
      setBusy(false);
      setRunning(undefined);
    }
  };
  const icon =
    error || verified ? (
      <LuRefreshCw />
    ) : next === "upload" ? (
      <LuHardDrive />
    ) : next === "download" ? (
      <LuDownload />
    ) : (
      <LuFileCheck2 />
    );
  return (
    <VStack
      id="campus-hosting-preview"
      align="stretch"
      spacing={2}
      borderWidth="1px"
      borderRadius="md"
      px={3}
      py={2.5}
    >
      <HStack justify="space-between" flexWrap="wrap" gap={2}>
        <HStack>
          <Text fontWeight="semibold" fontSize="sm">
            {t("CampusPack.hosting.title")}
          </Text>
          <Badge colorScheme="orange">
            {t("CampusPack.hosting.unpublished")}
          </Badge>
        </HStack>
        <HStack flexWrap="wrap">
          {error?.step === "download" && (
            <Button
              size="sm"
              variant="ghost"
              isDisabled={busy}
              onClick={() => void handleStep("upload")}
            >
              {t("CampusPack.hosting.restage")}
            </Button>
          )}
          <Button
            size="sm"
            id="campus-host-step"
            variant="outline"
            leftIcon={icon}
            onClick={() => void handleStep(next)}
            isDisabled={busy}
            isLoading={!!running}
            loadingText={t("CampusPack.hosting.running." + (running ?? next))}
          >
            {t(
              "CampusPack.hosting." +
                (error ? "retry" : verified ? "repeat" : next)
            )}
          </Button>
        </HStack>
      </HStack>
      {error && (
        <Text role="alert" fontSize="sm" color="orange.400">
          {t("MaintenanceSettingsPage.errors." + error.code, {
            defaultValue: t("MaintenanceSettingsPage.errors.unknown"),
          })}
        </Text>
      )}
      {report && !running && (
        <>
          <HStack role="status" fontSize="sm" spacing={1.5}>
            <LuCheck aria-hidden />
            <Text>{t("CampusPack.hosting.done." + report.step)}</Text>
          </HStack>
          <Box as="details" fontSize="xs" className="secondary-text">
            <Box as="summary" cursor="pointer">
              {t("CampusPack.hosting.summary", {
                total: report.files.length,
                size: formatByteSize(report.bytes),
              })}
            </Box>
            <VStack
              align="stretch"
              maxH="160px"
              overflowY="auto"
              mt={2}
              spacing={2}
            >
              {report.step !== "check" && (
                <Text userSelect="text">
                  {t("CampusPack.hosting.configId")} ·{" "}
                  {report.configId.slice(0, 12)}
                </Text>
              )}
              {report.files.map((file) => (
                <Box key={file.digest} overflowWrap="anywhere">
                  <Text fontWeight="medium">
                    {file.name || t("CampusPack.base")} ·{" "}
                    {formatByteSize(file.bytes)}
                    {file.reused ? " · " + t("CampusPack.hosting.reused") : ""}
                  </Text>
                  <Text fontFamily="mono" userSelect="text">
                    {file.pack ? "SHA-256" : "SHA-1"} {file.digest}
                  </Text>
                </Box>
              ))}
            </VStack>
          </Box>
          {report.installation && (
            <VStack
              align="stretch"
              spacing={1}
              fontSize="xs"
              className="secondary-text"
            >
              <Text>
                {t(
                  report.files.some((file) => file.pack)
                    ? "CampusPack.hosting.assembled"
                    : "CampusPack.hosting.additionsOnly",
                  {
                    bundled: report.installation.bundledFiles,
                    added: report.installation.addedMods,
                  }
                )}
              </Text>
              {report.installation.pendingFiles > 0 && (
                <Text>
                  {t("CampusPack.hosting.pendingFiles", {
                    total: report.installation.pendingFiles,
                  })}
                </Text>
              )}
            </VStack>
          )}
          {!report.installation && report.externalFiles > 0 && (
            <Text fontSize="xs" className="secondary-text">
              {t("CampusPack.hosting.external", {
                total: report.externalFiles,
              })}
            </Text>
          )}
        </>
      )}
    </VStack>
  );
}
