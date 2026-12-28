import { reactive, ref } from "vue";
import type { Genre, OfferKind, StoreId } from "../contract/contract";
import { STORE_IDS } from "./text";

/** In menu order. A code added to the contract and forgotten here does not compile. */
const ORDER: Record<Genre, number> = {
  action: 0, adventure: 1, rpg: 2, strategy: 3, simulation: 4, puzzle: 5, platformer: 6, shooter: 7,
  racing: 8, sports: 9, fighting: 10, horror: 11, narrative: 12, casual: 13, other: 14,
};
/** `none`: no known genre. */
export type GenreChoice = Genre | "none";
const GENRES: GenreChoice[] = [...(Object.keys(ORDER) as Genre[]).sort((a, b) => ORDER[a] - ORDER[b]), "none"];

type Game = { store: StoreId; kind: OfferKind; genre_codes: Genre[] };
const has = (game: Game, genre: GenreChoice): boolean => (genre === "none" ? game.genre_codes.length === 0 : game.genre_codes.includes(genre));

export type Filter = { stores: StoreId[]; genres: GenreChoice[]; dlc: boolean };
/** Kept from one screen to another and when leaving a game page, never saved: closing the window forgets them. */
export const filters = reactive({ home: { stores: [], genres: [], dlc: false } as Filter, history: { stores: [], genres: [], dlc: false } as Filter });
/** A filter leaves no game: the screen already shows the raccoon, so the side panel does without it. */
export const emptied = ref(false);

/** Below this, everything is visible at a glance. */
const ENOUGH = 6;

export const isActive = ({ stores, genres, dlc }: Filter): boolean => dlc || stores.length + genres.length > 0;
export function clearFilter(filter: Filter): void {
  filter.stores = [];
  filter.genres = [];
  filter.dlc = false;
}
export function toggle<T>(list: T[], value: T): void {
  const at = list.indexOf(value);
  if (at < 0) list.push(value);
  else list.splice(at, 1);
}

const matches = (game: Game, { stores, dlc }: Filter): boolean => (stores.length === 0 || stores.includes(game.store)) && (!dlc || game.kind === "dlc");
/** One of the chosen stores, one of the chosen genres, and only DLC if asked. */
export const keep = <T extends Game>(games: T[], filter: Filter): T[] =>
  games.filter((game) => matches(game, filter) && (filter.genres.length === 0 || filter.genres.some((genre) => has(game, genre))));

/** What the list lets the user choose. `null`: too few games for filtering to help. */
export function choices(games: Game[], filter: Filter): { stores: StoreId[]; genres: { genre: GenreChoice; count: number }[]; dlc: boolean } | null {
  const stores = STORE_IDS.filter((store) => games.some((game) => game.store === store));
  const here = games.filter((game) => matches(game, filter));
  const genres = GENRES.filter((genre) => games.some((game) => has(game, genre))).map((genre) => ({ genre, count: here.filter((game) => has(game, genre)).length }));
  const dlc = games.some((game) => game.kind === "dlc") && (filter.dlc || games.some((game) => game.kind !== "dlc"));
  if (!isActive(filter) && (games.length < ENOUGH || (stores.length < 2 && genres.length < 2 && !dlc))) return null;
  return { stores: stores.length > 1 ? stores : [], genres: genres.length > 1 ? genres : [], dlc };
}
