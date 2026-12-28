import { reactive, ref } from "vue";
import type { Genre, OfferKind, StoreId } from "../contract/contract";
import { STORE_IDS } from "./text";

/** Dans l'ordre du menu. Un code ajouté au contrat et oublié ici ne compile pas. */
const ORDER: Record<Genre, number> = {
  action: 0, adventure: 1, rpg: 2, strategy: 3, simulation: 4, puzzle: 5, platformer: 6, shooter: 7,
  racing: 8, sports: 9, fighting: 10, horror: 11, narrative: 12, casual: 13, other: 14,
};
/** `none` : aucun genre connu. */
export type GenreChoice = Genre | "none";
const GENRES: GenreChoice[] = [...(Object.keys(ORDER) as Genre[]).sort((a, b) => ORDER[a] - ORDER[b]), "none"];

type Game = { store: StoreId; kind: OfferKind; genre_codes: Genre[] };
const has = (game: Game, genre: GenreChoice): boolean => (genre === "none" ? game.genre_codes.length === 0 : game.genre_codes.includes(genre));

export type Filter = { stores: StoreId[]; genres: GenreChoice[]; dlc: boolean };
/** Gardés d'un écran à l'autre et au retour d'une fiche, jamais enregistrés : la fermeture les oublie. */
export const filters = reactive({ accueil: { stores: [], genres: [], dlc: false } as Filter, historique: { stores: [], genres: [], dlc: false } as Filter });
/** Un filtre ne laisse aucun jeu : l'écran montre déjà le raton, le volet s'en passe. */
export const emptied = ref(false);

/** En dessous, tout se voit d'un coup d'œil. */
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
/** Une des boutiques choisies, un des genres choisis, et les DLC seuls si c'est demandé. */
export const keep = <T extends Game>(games: T[], filter: Filter): T[] =>
  games.filter((game) => matches(game, filter) && (filter.genres.length === 0 || filter.genres.some((genre) => has(game, genre))));

/** Ce que la liste permet de choisir. `null` : trop peu pour que filtrer serve. */
export function choices(games: Game[], filter: Filter): { stores: StoreId[]; genres: { genre: GenreChoice; count: number }[]; dlc: boolean } | null {
  const stores = STORE_IDS.filter((store) => games.some((game) => game.store === store));
  const here = games.filter((game) => matches(game, filter));
  const genres = GENRES.filter((genre) => games.some((game) => has(game, genre))).map((genre) => ({ genre, count: here.filter((game) => has(game, genre)).length }));
  const dlc = games.some((game) => game.kind === "dlc") && (filter.dlc || games.some((game) => game.kind !== "dlc"));
  if (!isActive(filter) && (games.length < ENOUGH || (stores.length < 2 && genres.length < 2 && !dlc))) return null;
  return { stores: stores.length > 1 ? stores : [], genres: genres.length > 1 ? genres : [], dlc };
}
