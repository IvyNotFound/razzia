import { reactive, ref } from "vue";
import type { StoreId } from "../contract/contract";
import { STORE_IDS } from "./text";

/** Codes communs aux boutiques (`Genre`, `crates/contracts/src/offer.rs`), dans l'ordre du menu. */
export const GENRES = [
  "action", "adventure", "rpg", "strategy", "simulation", "puzzle", "platformer", "shooter",
  "racing", "sports", "horror", "casual", "narrative", "fighting", "other",
] as const;
export type Genre = (typeof GENRES)[number];

/** Les genres arriveront avec chaque jeu. Sans eux, seul le filtre par boutique s'affiche. */
type Game = { store: StoreId; genre_codes?: readonly string[] };
const has = (game: Game, genre: Genre): boolean => game.genre_codes?.includes(genre) ?? false;

export type Filter = { stores: StoreId[]; genres: Genre[] };
/** Gardés d'un écran à l'autre et au retour d'une fiche, jamais enregistrés : la fermeture les oublie. */
export const filters = reactive({ accueil: { stores: [], genres: [] } as Filter, historique: { stores: [], genres: [] } as Filter });
/** Un filtre ne laisse aucun jeu : l'écran montre déjà le raton, le volet s'en passe. */
export const emptied = ref(false);

/** En dessous, tout se voit d'un coup d'œil. */
const ENOUGH = 6;

export const isActive = ({ stores, genres }: Filter): boolean => stores.length + genres.length > 0;
export function clearFilter(filter: Filter): void {
  filter.stores = [];
  filter.genres = [];
}
export function toggle<T>(list: T[], value: T): void {
  const at = list.indexOf(value);
  if (at < 0) list.push(value);
  else list.splice(at, 1);
}

const inStores = (game: Game, { stores }: Filter): boolean => stores.length === 0 || stores.includes(game.store);
/** Une des boutiques choisies, et un des genres choisis. */
export const keep = <T extends Game>(games: T[], filter: Filter): T[] =>
  games.filter((game) => inStores(game, filter) && (filter.genres.length === 0 || filter.genres.some((genre) => has(game, genre))));

/** Ce que la liste permet de choisir. `null` : trop peu pour que filtrer serve. */
export function choices(games: Game[], filter: Filter): { stores: StoreId[]; genres: { genre: Genre; count: number }[] } | null {
  const stores = STORE_IDS.filter((store) => games.some((game) => game.store === store));
  const here = games.filter((game) => inStores(game, filter));
  const genres = GENRES.filter((genre) => games.some((game) => has(game, genre))).map((genre) => ({ genre, count: here.filter((game) => has(game, genre)).length }));
  if (!isActive(filter) && (games.length < ENOUGH || (stores.length < 2 && genres.length < 2))) return null;
  return { stores: stores.length > 1 ? stores : [], genres: genres.length > 1 ? genres : [] };
}
