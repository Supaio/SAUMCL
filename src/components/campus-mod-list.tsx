import {
  Badge,
  Box,
  Button,
  HStack,
  Icon,
  IconButton,
  Input,
  InputGroup,
  InputLeftElement,
  Modal,
  ModalBody,
  ModalCloseButton,
  ModalContent,
  ModalHeader,
  ModalOverlay,
  Text,
  VStack,
  useDisclosure,
} from "@chakra-ui/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { LuChevronRight, LuList, LuSearch, LuX } from "react-icons/lu";
import type { CampusDraft } from "@/models/maintenance";
import { campusModSource } from "@/utils/home-servers";

interface ListProps {
  profile: CampusDraft;
  onRemove?: (fileName: string) => void;
  busy?: boolean;
}

export function CampusModList({ profile, onRemove, busy }: ListProps) {
  const { t } = useTranslation();
  const [search, setSearch] = useState("");
  const client = profile.client;
  if (!client) return null;
  const term = search.trim().toLowerCase();
  const extra = client.extraMods.filter((item) =>
    (item.name + " " + item.fileName).toLowerCase().includes(term)
  );
  const included = client.includedMods.filter((name) =>
    name.toLowerCase().includes(term)
  );
  const total = client.includedMods.length + client.extraMods.length;
  return (
    <VStack align="stretch" spacing={3}>
      {(total > 5 || search) && (
        <InputGroup size="sm">
          <InputLeftElement pointerEvents="none">
            <Icon as={LuSearch} />
          </InputLeftElement>
          <Input
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            placeholder={t("CampusPack.filter")}
            aria-label={t("CampusPack.filter")}
          />
        </InputGroup>
      )}
      {term && !extra.length && !included.length && (
        <Text fontSize="sm" className="secondary-text">
          {t("CampusPack.noResults")}
        </Text>
      )}
      {(!term || extra.length > 0) && (
        <Box>
          <HStack mb={2}>
            <Text fontSize="sm" fontWeight="semibold">
              {t("CampusPack.extra")}
            </Text>
            <Badge colorScheme="blue">{extra.length}</Badge>
          </HStack>
          {!extra.length && (
            <Text fontSize="sm" className="secondary-text">
              {t("CampusPack.noExtras")}
            </Text>
          )}
          <Box maxH="192px" overflowY="auto">
            {extra.map((item) => (
              <HStack key={item.fileName} py={1.5} borderTopWidth="1px">
                <Box flex={1} minW={0} overflowWrap="anywhere">
                  <Text fontSize="sm" fontWeight="medium">
                    {item.name}
                  </Text>
                  <Text
                    fontSize="xs"
                    className="secondary-text"
                    userSelect="text"
                  >
                    {item.fileName}
                  </Text>
                </Box>
                {item.url ? (
                  <Badge colorScheme="gray" fontSize="xs" textTransform="none">
                    {campusModSource(item.url, item.fileName)}
                  </Badge>
                ) : (
                  <Badge colorScheme="orange">{t("CampusPack.local")}</Badge>
                )}
                {onRemove && (
                  <IconButton
                    aria-label={t("CampusPack.remove", { name: item.name })}
                    size="sm"
                    variant="ghost"
                    isDisabled={busy}
                    icon={<LuX />}
                    onClick={() => onRemove(item.fileName)}
                  />
                )}
              </HStack>
            ))}
          </Box>
        </Box>
      )}
      {(!term || included.length > 0) && (
        <Box>
          <HStack mb={2}>
            <Text fontSize="sm" fontWeight="semibold">
              {t("CampusPack.included")}
            </Text>
            <Badge>{included.length}</Badge>
          </HStack>
          <Box
            maxH="218px"
            overflowY="auto"
            userSelect="text"
            tabIndex={included.length > 6 ? 0 : undefined}
          >
            {included.map((name) => (
              <Text
                key={name}
                fontSize="sm"
                py={1.5}
                borderTopWidth="1px"
                overflowWrap="anywhere"
              >
                {name}
              </Text>
            ))}
          </Box>
          {!included.length && (
            <Text fontSize="sm" className="secondary-text">
              {t("CampusPack.noIncluded")}
            </Text>
          )}
        </Box>
      )}
    </VStack>
  );
}

export function CampusPackSummary({ profile }: { profile: CampusDraft }) {
  const { t } = useTranslation();
  const { isOpen, onOpen, onClose } = useDisclosure();
  const client = profile.client;
  if (!client)
    return (
      <Text fontSize="xs" className="secondary-text">
        {t("CampusClientModal.version", { version: profile.modpackVersion })}
      </Text>
    );
  const title = [client.name, profile.modpackVersion].filter(Boolean).join(" ");
  const count = t("CampusPack.count", {
    base: client.includedMods.length,
    extra: client.extraMods.length,
  });
  return (
    <>
      <Button
        variant="link"
        size="xs"
        maxW="100%"
        alignSelf="flex-start"
        color="var(--home-accent, currentColor)"
        aria-label={t("CampusPack.details") + " " + title + " " + count}
        title={title + " · " + count}
        leftIcon={<LuList />}
        rightIcon={<LuChevronRight />}
        onClick={onOpen}
      >
        <Text as="span" minW={0} noOfLines={1} whiteSpace="normal">
          {title || t("CampusPack.details")}
        </Text>
        <Text as="span" ml={1} flexShrink={0}>
          {count}
        </Text>
      </Button>
      {isOpen && (
        <Modal
          isOpen={isOpen}
          onClose={onClose}
          size="lg"
          scrollBehavior="inside"
        >
          <ModalOverlay />
          <ModalContent id="campus-mod-list" maxH="85vh">
            <ModalHeader pr={10} pb={3}>
              <Text fontSize="md" overflowWrap="anywhere">
                {title || t("CampusPack.details")}
              </Text>
              <Text
                fontSize="sm"
                className="secondary-text"
                fontWeight="normal"
              >
                {[
                  profile.minecraftVersion &&
                    "Minecraft " + profile.minecraftVersion,
                  profile.loader !== "none" && profile.loader,
                  profile.loaderVersion,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </Text>
            </ModalHeader>
            <ModalCloseButton />
            <ModalBody pb={5}>
              <CampusModList profile={profile} />
            </ModalBody>
          </ModalContent>
        </Modal>
      )}
    </>
  );
}
