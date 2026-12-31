import {
  Badge,
  Box,
  Button,
  Divider,
  FormControl,
  FormLabel,
  HStack,
  Input,
  SimpleGrid,
  Spinner,
  Switch,
  Text,
  VStack,
} from "@chakra-ui/react";
import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { LuFileArchive, LuPlus, LuSearch } from "react-icons/lu";
import CampusHostingPreview from "@/components/campus-hosting-preview";
import { CampusModList } from "@/components/campus-mod-list";
import CampusResourcePicker, {
  type CampusSelection,
  type PickerMode,
} from "@/components/campus-resource-picker";
import { useSharedModals } from "@/contexts/shared-modal";
import type {
  CampusClient,
  CampusDraft,
  CampusMod,
} from "@/models/maintenance";
import { MaintenanceService } from "@/services/maintenance";
import { ResourceService } from "@/services/resource";
import {
  campusModConflict,
  hasCampusPack,
  hasLocalFiles,
  newCampusClient,
} from "@/utils/home-servers";

interface Props {
  draft: CampusDraft;
  busy: boolean;
  setBusy: (busy: boolean) => void;
  onChange: (draft: CampusDraft) => void;
  onError: (error: unknown) => void;
}

const loaders: Record<string, CampusDraft["loader"]> = {
  Unknown: "none",
  Fabric: "fabric",
  Forge: "forge",
  LegacyForge: "forge",
  Cleanroom: "forge",
  NeoForge: "neoforge",
  Quilt: "quilt",
};

export default function CampusPackEditor({
  draft,
  busy,
  setBusy,
  onChange,
  onError,
}: Props) {
  const { t } = useTranslation();
  const { openGenericConfirmDialog } = useSharedModals();
  const [picker, setPicker] = useState<PickerMode>();
  const [issue, setIssue] = useState("");
  const [inspecting, setInspecting] = useState(false);
  const client = draft.client ?? newCampusClient();
  const update = (patch: Partial<CampusClient>) =>
    onChange({ ...draft, client: { ...client, ...patch } });
  const handleAdd = (item: CampusMod) => {
    const conflict = campusModConflict(client, item);
    if (conflict) {
      setIssue(t("CampusPack." + conflict, { name: item.name }));
      return;
    }
    if (client.extraMods.length >= 100) {
      setIssue(t("CampusPack.limit"));
      return;
    }
    update({ extraMods: [...client.extraMods, item] });
  };

  const handleInspect = async (
    source: CampusClient["source"],
    selection?: CampusSelection
  ) => {
    if (busy) return;
    setBusy(true);
    setIssue("");
    try {
      let input: Parameters<typeof MaintenanceService.inspectModpack>[0];
      if (source === "local") {
        const path = await open({
          multiple: false,
          filters: [{ name: "Modpack", extensions: ["zip", "mrpack"] }],
        });
        if (!path || typeof path !== "string") return;
        input = { path };
      } else if (
        source === "curseforge" &&
        selection?.project.id &&
        selection.file.fileId
      ) {
        const { project, file } = selection;
        const response = await ResourceService.fetchCurseForgePackArchive(
          selection.project.id,
          selection.file.fileId
        );
        if (response.status !== "success") throw "CURSEFORGE_FILES_MISSING";
        input = {
          downloadUrl: response.data.url,
          expectedSha1: response.data.sha1 || undefined,
          projectId: Number(project.id),
          fileId: file.fileId,
        };
      } else if (source === "modrinth" && selection) {
        input = {
          downloadUrl: selection.file.downloadUrl,
          expectedSha1: selection.file.sha1 || undefined,
        };
      } else if (source === "direct" && draft.modpackUrl.trim()) {
        input = { downloadUrl: draft.modpackUrl.trim() };
      } else throw "PACK_DOWNLOAD_FAILED";
      setInspecting(true);
      const { metadata, sha256, includedMods } =
        await MaintenanceService.inspectModpack(input);
      const loader = loaders[metadata.modLoader?.loaderType || "Unknown"];
      if (!loader) throw "PACK_FORMAT_UNSUPPORTED";
      const next: CampusClient = {
        ...client,
        source,
        name: selection?.project.name || metadata.name,
        projectId: input.projectId ?? null,
        fileId: input.fileId ?? null,
        includedMods,
      };
      if (
        client.extraMods.length &&
        (loader !== draft.loader ||
          metadata.clientVersion !== draft.minecraftVersion ||
          client.extraMods.some((item) =>
            campusModConflict({ ...next, extraMods: [] }, item)
          ))
      ) {
        setIssue(t("CampusPack.checkExtras"));
        return;
      }
      onChange({
        ...draft,
        client: next,
        minecraftVersion: metadata.clientVersion,
        loader,
        loaderVersion: metadata.modLoader?.version || "",
        modpackVersion:
          metadata.version?.trim() ||
          selection?.file.name ||
          (source === "direct" ? draft.modpackVersion : ""),
        modpackSha256: sha256,
        modpackUrl: input.downloadUrl ?? "",
      });
    } catch (error) {
      onError(error);
    } finally {
      setInspecting(false);
      setBusy(false);
    }
  };

  const handleSelect = (selection: CampusSelection) => {
    setPicker(undefined);
    setIssue("");
    if (selection.mode !== "mod") {
      void handleInspect(selection.mode, selection);
      return;
    }
    const { file, project } = selection;
    handleAdd({
      name: project.translatedName || project.name,
      fileName: file.fileName,
      url: file.downloadUrl,
      sha1: file.sha1,
    });
  };

  const handleLocalMod = async () => {
    setBusy(true);
    setIssue("");
    try {
      const path = await open({
        multiple: false,
        filters: [{ name: "Minecraft Mod", extensions: ["jar"] }],
      });
      if (path && typeof path === "string")
        handleAdd(await MaintenanceService.inspectMod(path));
    } catch (error) {
      onError(error);
    } finally {
      setBusy(false);
    }
  };

  const handleClear = () =>
    openGenericConfirmDialog({
      title: t("CampusPack.clear"),
      body: t("CampusPack.clearWarning"),
      btnOK: t("General.confirm"),
      onOKCallback: () => {
        setIssue("");
        onChange({
          ...draft,
          client: undefined,
          modpackUrl: "",
          modpackSha256: "",
          modpackVersion: "",
        });
      },
    });
  const hasPack = hasCampusPack(draft);
  const field = (key: "modpackVersion" | "modpackSha256" | "modpackUrl") => (
    <FormControl>
      <FormLabel fontSize="sm">
        {t("MaintenanceSettingsPage.fields." + key)}
      </FormLabel>
      <Input
        size="sm"
        isDisabled={busy}
        value={draft[key]}
        placeholder={key === "modpackUrl" ? "https://…" : undefined}
        maxLength={key === "modpackUrl" ? 2048 : 64}
        onChange={(e) => {
          const value = e.target.value;
          if (key === "modpackUrl" && value !== draft.modpackUrl) {
            onChange({
              ...draft,
              modpackUrl: value,
              modpackSha256: "",
              client: {
                ...client,
                source: "direct",
                projectId: null,
                fileId: null,
                name: "",
                includedMods: [],
              },
            });
          } else onChange({ ...draft, [key]: value });
        }}
      />
    </FormControl>
  );
  return (
    <VStack align="stretch" spacing={4} id="campus-pack-editor">
      <HStack justify="space-between" flexWrap="wrap" gap={2}>
        <Text fontWeight="semibold" fontSize="sm">
          {t("CampusPack.base")}
        </Text>
        <HStack flexWrap="wrap">
          {(["curseforge", "modrinth"] as const).map((mode) => (
            <Button
              key={mode}
              size="sm"
              variant="outline"
              leftIcon={<LuSearch />}
              isDisabled={busy}
              onClick={() => setPicker(mode)}
            >
              {mode === "curseforge" ? "CurseForge" : "Modrinth"}
            </Button>
          ))}
          <Button
            size="sm"
            variant="outline"
            id="campus-inspect-pack"
            leftIcon={<LuFileArchive />}
            isDisabled={busy}
            onClick={() => void handleInspect("local")}
          >
            {t("CampusPack.localPack")}
          </Button>
        </HStack>
      </HStack>
      {inspecting && (
        <HStack role="status">
          <Spinner size="sm" />
          <Text fontSize="sm">{t("CampusPack.inspecting")}</Text>
        </HStack>
      )}
      {client.name && (
        <HStack justify="space-between" flexWrap="wrap" gap={2}>
          <Box minW={0} flex={1}>
            <Text fontSize="md" fontWeight="semibold" overflowWrap="anywhere">
              {client.name}
            </Text>
            <Text fontSize="sm" className="secondary-text">
              {[
                draft.minecraftVersion && "Minecraft " + draft.minecraftVersion,
                draft.loader !== "none" && draft.loader,
                draft.loaderVersion,
              ]
                .filter(Boolean)
                .join(" · ")}
            </Text>
          </Box>
          <Badge>{t("CampusPack.sources." + client.source)}</Badge>
          <Button
            size="xs"
            isDisabled={busy}
            variant="ghost"
            onClick={handleClear}
          >
            {t("CampusPack.clear")}
          </Button>
        </HStack>
      )}
      {client.source === "direct" && (
        <HStack align="flex-end">
          {field("modpackUrl")}
          <Button
            size="sm"
            variant="outline"
            flexShrink={0}
            onClick={() => void handleInspect("direct")}
            isDisabled={busy || !draft.modpackUrl.trim()}
          >
            {t("CampusPack.inspect")}
          </Button>
        </HStack>
      )}
      {hasPack && (
        <>
          <SimpleGrid columns={{ base: 1, md: 2 }} gap={3} alignItems="end">
            {field("modpackVersion")}
            <FormControl
              display="flex"
              alignItems="center"
              justifyContent="space-between"
              minH={8}
            >
              <FormLabel fontSize="sm" mb={0} htmlFor="campus-preload">
                {t("CampusPack.preload")}
              </FormLabel>
              <Switch
                id="campus-preload"
                isChecked={client.preload}
                isDisabled={busy}
                onChange={(event) => update({ preload: event.target.checked })}
              />
            </FormControl>
          </SimpleGrid>
          {client.source === "direct" ? (
            field("modpackSha256")
          ) : (
            <Box as="details" fontSize="xs" className="secondary-text">
              <Box as="summary" cursor="pointer">
                {t("CampusPack.verification")}
              </Box>
              <Text mt={1} userSelect="text" overflowWrap="anywhere">
                {draft.modpackUrl}
              </Text>
              <Text userSelect="text" overflowWrap="anywhere">
                SHA-256 {draft.modpackSha256}
              </Text>
            </Box>
          )}
        </>
      )}
      {hasLocalFiles(draft) && (
        <CampusHostingPreview draft={draft} busy={busy} setBusy={setBusy} />
      )}
      <Divider />
      <HStack justify="space-between" flexWrap="wrap" gap={2}>
        <Text fontSize="sm" fontWeight="semibold">
          {t("CampusPack.details")}
        </Text>
        <HStack flexWrap="wrap">
          <Button
            size="sm"
            isDisabled={
              busy ||
              !hasPack ||
              !draft.minecraftVersion ||
              draft.loader === "none"
            }
            variant="outline"
            leftIcon={<LuPlus />}
            onClick={() => setPicker("mod")}
          >
            {t("CampusPack.add")}
          </Button>
          <Button
            size="sm"
            isDisabled={busy || !hasPack}
            variant="outline"
            onClick={() => void handleLocalMod()}
          >
            {t("CampusPack.localMod")}
          </Button>
        </HStack>
      </HStack>
      {issue && (
        <Text role="alert" color="orange.400" fontSize="sm">
          {issue}
        </Text>
      )}
      {draft.client && (hasPack || client.extraMods.length > 0) ? (
        <CampusModList
          profile={draft}
          busy={busy}
          onRemove={(fileName) => {
            setIssue("");
            update({
              extraMods: client.extraMods.filter(
                (item) => item.fileName !== fileName
              ),
            });
          }}
        />
      ) : (
        <Text className="secondary-text" fontSize="sm">
          {t("CampusPack.chooseFirst")}
        </Text>
      )}
      {picker && (
        <CampusResourcePicker
          mode={picker}
          profile={draft}
          onClose={() => setPicker(undefined)}
          onSelect={handleSelect}
        />
      )}
    </VStack>
  );
}
