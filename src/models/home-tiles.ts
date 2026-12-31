export interface HomeTileRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface HomeTileDefinition {
  id: string;
  defaultWidth: number;
  defaultHeight: number;
  minWidth: number;
  minHeight: number;
  legacySizeKey?: string;
}

export type HomeTilePreferences = Record<string, Partial<HomeTileRect>>;
export type HomeTileLayout = Record<string, HomeTileRect>;
export type HomeTileOperation = "move" | "width" | "height" | "both";

export const HOME_TILES_LAYOUT_KEY = "saumcl.homeTiles.layout";
// Keep custom placements from the three-tile layout intact.
export const HOME_COMPACT_LAYOUT_KEY = "saumcl.homeTiles.compact";
export const HOME_COMPACT_TILES: HomeTileDefinition[] = [
  {
    id: "home-compact",
    defaultWidth: 348,
    defaultHeight: 121,
    minWidth: 292,
    minHeight: 121,
  },
];

export const HOME_TILE_DEFINITIONS: HomeTileDefinition[] = [
  {
    id: "home-servers",
    defaultWidth: 420,
    defaultHeight: 172,
    minWidth: 320,
    minHeight: 128,
    legacySizeKey: "saumcl.homeServersCard.size",
  },
  {
    id: "playtime-calendar",
    defaultWidth: 420,
    defaultHeight: 306,
    minWidth: 280,
    minHeight: 176,
  },
  {
    id: "home-rewards",
    defaultWidth: 420,
    defaultHeight: 80,
    minWidth: 280,
    minHeight: 62,
  },
];
