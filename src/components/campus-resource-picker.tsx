import {
  Box,
  Button,
  HStack,
  Icon,
  Input,
  Modal,
  ModalBody,
  ModalCloseButton,
  ModalContent,
  ModalHeader,
  ModalOverlay,
  Spinner,
  Text,
  VStack,
} from "@chakra-ui/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { LuArrowLeft, LuChevronRight, LuSearch } from "react-icons/lu";
import { ModLoaderType } from "@/enums/instance";
import { OtherResourceSource, OtherResourceType } from "@/enums/resource";
import type { CampusDraft } from "@/models/maintenance";
import type {
  OtherResourceFileInfo,
  OtherResourceInfo,
  OtherResourceVersionPack,
} from "@/models/resource";
import { ResourceService } from "@/services/resource";
import { campusModSource } from "@/utils/home-servers";

export type PickerMode = "curseforge" | "modrinth" | "mod";
export interface CampusSelection {
  mode: PickerMode;
  project: OtherResourceInfo;
  file: OtherResourceFileInfo;
}

interface Props {
  mode: PickerMode;
  profile: CampusDraft;
  onClose: () => void;
  onSelect: (selection: CampusSelection) => void;
}

const loaders = {
  none: ModLoaderType.Unknown,
  forge: ModLoaderType.Forge,
  neoforge: ModLoaderType.NeoForge,
  fabric: ModLoaderType.Fabric,
  quilt: ModLoaderType.Quilt,
};

export default function CampusResourcePicker({
  mode,
  profile,
  onClose,
  onSelect,
}: Props) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<OtherResourceInfo[]>();
  const [nextPage, setNextPage] = useState(0);
  const [project, setProject] = useState<OtherResourceInfo>();
  const [versions, setVersions] = useState<OtherResourceVersionPack[]>([]);
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);
  const [modSource, setModSource] = useState(OtherResourceSource.Modrinth);
  const mod = mode === "mod";
  const source = mod
    ? modSource
    : mode === "curseforge"
      ? OtherResourceSource.CurseForge
      : OtherResourceSource.Modrinth;
  const type = mod ? OtherResourceType.Mod : OtherResourceType.ModPack;
  const game = mod ? profile.minecraftVersion.trim() : "";
  const loader =
    mod && profile.loader !== "none" ? loaders[profile.loader] : "All";

  const handleSearch = async (page = 0) => {
    if (pending) return;
    setPending(true);
    setFailed(false);
    if (!page) setResults(undefined);
    try {
      const response = await ResourceService.fetchResourceListByName(
        type,
        query.trim(),
        game,
        "All",
        "relevance",
        source,
        page,
        20
      );
      if (response.status !== "success") throw new Error();
      const { list, total, pageSize } = response.data;
      setResults((previous) => [
        ...(page ? (previous ?? []) : []),
        ...list.filter((p) => p.id),
      ]);
      setNextPage(list.length && (page + 1) * pageSize < total ? page + 1 : 0);
    } catch {
      setFailed(true);
    } finally {
      setPending(false);
    }
  };

  const handleProject = async (item: OtherResourceInfo) => {
    if (!item.id || pending) return;
    setProject(item);
    setVersions([]);
    setPending(true);
    setFailed(false);
    try {
      const response = await ResourceService.fetchResourceVersionPacks(
        item.id,
        loader,
        game ? [game] : [],
        source,
        type
      );
      if (response.status !== "success") throw new Error();
      const seen = new Set<string>();
      setVersions(
        response.data
          .map((group) => ({
            ...group,
            items: group.items.filter((file) => {
              if (!mod)
                return mode === "curseforge"
                  ? !!file.fileId
                  : !!file.downloadUrl;
              const key = file.sha1;
              if (
                !/^[a-f0-9]{40}$/i.test(key) ||
                campusModSource(file.downloadUrl, file.fileName) !== source ||
                seen.has(key) ||
                /-(?:sources|javadoc|dev)\.jar$/i.test(file.fileName) ||
                (file.loader &&
                  loader !== "All" &&
                  file.loader.toLowerCase() !== loader.toLowerCase())
              )
                return false;
              seen.add(key);
              return true;
            }),
          }))
          .filter((group) => group.items.length)
      );
    } catch {
      setFailed(true);
    } finally {
      setPending(false);
    }
  };

  return (
    <Modal isOpen onClose={onClose} size="lg" scrollBehavior="inside">
      <ModalOverlay />
      <ModalContent maxH="82vh" id="campus-resource-picker">
        <ModalHeader fontSize="md" pr={10}>
          {mod ? t("CampusPack.add") : source + " · " + t("CampusPack.base")}
        </ModalHeader>
        <ModalCloseButton />
        <ModalBody pb={5}>
          <VStack align="stretch" spacing={3}>
            {mod && (
              <HStack flexWrap="wrap" justify="space-between">
                <HStack spacing={1}>
                  {[
                    OtherResourceSource.Modrinth,
                    OtherResourceSource.CurseForge,
                  ].map((provider) => (
                    <Button
                      key={provider}
                      size="sm"
                      colorScheme={source === provider ? "blue" : "gray"}
                      variant={source === provider ? "solid" : "ghost"}
                      aria-pressed={source === provider}
                      isDisabled={pending}
                      onClick={() => {
                        if (provider === source) return;
                        setModSource(provider);
                        setProject(undefined);
                        setVersions([]);
                        setResults(undefined);
                        setNextPage(0);
                        setFailed(false);
                      }}
                    >
                      {provider}
                    </Button>
                  ))}
                </HStack>
                <Text fontSize="sm" className="secondary-text">
                  {[game, loader !== "All" && loader]
                    .filter(Boolean)
                    .join(" · ")}
                </Text>
              </HStack>
            )}
            {project ? (
              <HStack>
                <Button
                  size="sm"
                  variant="ghost"
                  leftIcon={<LuArrowLeft />}
                  isDisabled={pending}
                  onClick={() => {
                    setProject(undefined);
                    setFailed(false);
                  }}
                >
                  {t("CampusPack.back")}
                </Button>
                <Text fontWeight="semibold" fontSize="sm" noOfLines={2}>
                  {project.name}
                </Text>
              </HStack>
            ) : (
              <HStack
                as="form"
                onSubmit={(event) => {
                  event.preventDefault();
                  void handleSearch();
                }}
              >
                <Input
                  autoFocus
                  size="sm"
                  isDisabled={pending}
                  placeholder={t(
                    mod ? "CampusPack.modSearch" : "CampusPack.packSearch",
                    { source }
                  )}
                  value={query}
                  onChange={(event) => {
                    setQuery(event.target.value);
                    setResults(undefined);
                    setFailed(false);
                    setNextPage(0);
                  }}
                />
                <Button
                  type="submit"
                  size="sm"
                  colorScheme="blue"
                  flexShrink={0}
                  leftIcon={<LuSearch />}
                  isDisabled={pending}
                >
                  {t("CampusPack.search")}
                </Button>
              </HStack>
            )}
            {failed && (
              <Text role="alert" fontSize="sm">
                {t("CampusPack.lookupFailed")}
              </Text>
            )}
            {!project &&
              results?.map((item) => (
                <Button
                  key={item.id}
                  variant="ghost"
                  h="auto"
                  py={2}
                  px={2}
                  textAlign="left"
                  justifyContent="space-between"
                  whiteSpace="normal"
                  isDisabled={pending}
                  onClick={() => void handleProject(item)}
                >
                  <Box minW={0} flex={1}>
                    <Text fontSize="sm">
                      {item.translatedName || item.name}
                    </Text>
                    <Text
                      fontSize="xs"
                      fontWeight="normal"
                      className="secondary-text"
                      noOfLines={2}
                      mt={1}
                    >
                      {item.translatedDescription ||
                        item.description ||
                        item.author}
                    </Text>
                  </Box>
                  <Icon as={LuChevronRight} ml={3} />
                </Button>
              ))}
            {project &&
              versions.map((group) => (
                <Box key={group.name}>
                  <Text
                    fontSize="xs"
                    fontWeight="semibold"
                    mb={1}
                    className="secondary-text"
                  >
                    Minecraft {group.name}
                  </Text>
                  {group.items.map((file) => (
                    <Button
                      key={file.fileId || file.downloadUrl}
                      variant="ghost"
                      width="100%"
                      h="auto"
                      py={2}
                      px={2}
                      justifyContent="space-between"
                      whiteSpace="normal"
                      textAlign="left"
                      onClick={() => onSelect({ mode, project, file })}
                    >
                      <Box minW={0} flex={1} overflowWrap="anywhere">
                        <Text fontSize="sm">{file.name}</Text>
                        <Text
                          fontSize="xs"
                          fontWeight="normal"
                          className="secondary-text"
                          mt={1}
                        >
                          {[
                            mod && file.fileName,
                            file.loader,
                            file.fileDate?.slice(0, 10),
                          ]
                            .filter(Boolean)
                            .join(" · ")}
                        </Text>
                      </Box>
                      <Text fontSize="xs" ml={3}>
                        {t(mod ? "CampusPack.useMod" : "CampusPack.inspect")}
                      </Text>
                    </Button>
                  ))}
                </Box>
              ))}
            {pending && <Spinner alignSelf="center" size="sm" />}
            {!pending &&
              !failed &&
              (project ? !versions.length : results?.length === 0) && (
                <Text fontSize="sm">
                  {t(
                    project ? "CampusPack.noVersions" : "CampusPack.noResults"
                  )}
                </Text>
              )}
            {!project && nextPage > 0 && !pending && (
              <Button
                size="sm"
                variant="outline"
                onClick={() => void handleSearch(nextPage)}
              >
                {t("CampusPack.more")}
              </Button>
            )}
          </VStack>
        </ModalBody>
      </ModalContent>
    </Modal>
  );
}
