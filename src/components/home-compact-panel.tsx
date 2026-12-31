import { Box } from "@chakra-ui/react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { LuServer } from "react-icons/lu";
import { HomeTile, HomeTileBoard } from "@/components/common/home-tile";
import HomeRewardsCard from "@/components/home-rewards-card";
import HomeServersCard from "@/components/home-servers-card";
import PlaytimeCalendarCard from "@/components/playtime-calendar-card";
import {
  HOME_COMPACT_LAYOUT_KEY,
  HOME_COMPACT_TILES,
} from "@/models/home-tiles";

type Section = "servers" | "calendar" | "rewards";

export default function HomeCompactPanel() {
  const { t } = useTranslation();
  const [open, setOpen] = useState<Section | null>(null);
  const toggle = (section: Section) =>
    setOpen((current) => (current === section ? null : section));

  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      if (
        event.target instanceof Element &&
        !event.target.closest("#home-compact-card, .chakra-portal")
      )
        setOpen(null);
    };
    const escape = (event: KeyboardEvent) => {
      if (
        event.key !== "Escape" ||
        event.defaultPrevented ||
        document.querySelector('[aria-modal="true"]')
      )
        return;
      setOpen(null);
      document
        .getElementById(`home-${open}-toggle`)
        ?.focus({ preventScroll: true });
    };
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("keydown", escape);
    };
  }, [open]);

  return (
    <HomeTileBoard
      definitions={HOME_COMPACT_TILES}
      storageKey={HOME_COMPACT_LAYOUT_KEY}
    >
      <HomeTile
        tileId="home-compact"
        title={t("HomeTile.overview")}
        icon={LuServer}
      >
        {(moveHandle) => (
          <Box id="home-compact-panel" lineHeight="1.25">
            <HomeServersCard
              moveHandle={moveHandle}
              expanded={open === "servers"}
              onToggle={() => toggle("servers")}
            />
            <PlaytimeCalendarCard
              expanded={open === "calendar"}
              onToggle={() => toggle("calendar")}
            />
            <HomeRewardsCard
              expanded={open === "rewards"}
              onToggle={() => toggle("rewards")}
            />
          </Box>
        )}
      </HomeTile>
    </HomeTileBoard>
  );
}
