import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ApiError, AppSnapshot, GameDetails, History, OfferId, Settings, StoreId } from "./contract/contract";

/** Page du projet, ou nouveau signalement avec les versions de razzia et de Windows. */
export type Link = "project" | "bug";

/** Les commandes d'`AppApi` (`crates/contracts/src/api.rs`). */
export interface Api {
  getSnapshot(): Promise<AppSnapshot>;
  getHistory(): Promise<History>;
  checkNow(): Promise<void>;
  setPaused(paused: boolean): Promise<void>;
  login(store: StoreId): Promise<void>;
  logout(store: StoreId): Promise<void>;
  openOffer(offer: OfferId): Promise<void>;
  markOwned(offer: OfferId): Promise<void>;
  unmarkOwned(offer: OfferId): Promise<void>;
  /** Retire une offre de l'accueil, ou l'y remet. */
  dismissOffer(offer: OfferId): Promise<void>;
  restoreOffer(offer: OfferId): Promise<void>;
  getDetails(offer: OfferId): Promise<GameDetails>;
  saveSettings(settings: Settings): Promise<void>;
  /** La version trouvée, ou `null` si razzia est à jour. */
  searchUpdate(): Promise<string | null>;
  /** Ferme l'application avant de répondre : une réponse est toujours une erreur. */
  installUpdate(): Promise<void>;
  /** Ouvre une adresse fixée côté Rust, dans le navigateur de l'utilisateur. */
  openLink(link: Link): Promise<void>;
  /** Version du programme, la même que dans un signalement. */
  getVersion(): Promise<string>;
  onSnapshot(listener: (snapshot: AppSnapshot) => void): Promise<unknown>;
  /** L'heure courante, figée sur les données fictives. */
  now(): number;
}

export const tauriApi: Api = {
  getSnapshot: () => invoke("get_snapshot"),
  getHistory: () => invoke("get_history"),
  checkNow: () => invoke("check_now"),
  setPaused: (paused) => invoke("set_paused", { paused }),
  login: (store) => invoke("login", { store }),
  logout: (store) => invoke("logout", { store }),
  openOffer: (offer) => invoke("open_offer", { offer }),
  markOwned: (offer) => invoke("mark_owned", { offer }),
  unmarkOwned: (offer) => invoke("unmark_owned", { offer }),
  dismissOffer: (offer) => invoke("dismiss_offer", { offer }),
  restoreOffer: (offer) => invoke("restore_offer", { offer }),
  getDetails: (offer) => invoke("get_details", { offer }),
  saveSettings: (settings) => invoke("save_settings", { settings }),
  searchUpdate: () => invoke("search_update"),
  installUpdate: () => invoke("install_update"),
  openLink: (link) => invoke("open_link", { link }),
  getVersion: () => invoke("get_version"),
  onSnapshot: (listener) => listen<AppSnapshot>("snapshot", (event) => listener(event.payload)),
  now: () => Date.now(),
};

const API_ERRORS: Record<ApiError, true> = {
  offline: true,
  busy: true,
  unknown_offer: true,
  invalid_settings: true,
  closed_by_user: true,
  login_refused: true,
  store_changed: true,
  claim_pending: true,
  update_refused: true,
  storage: true,
  internal: true,
};

/** Ce qui n'est pas un code du contrat est une erreur interne. */
export const toApiError = (error: unknown): ApiError =>
  typeof error === "string" && Object.hasOwn(API_ERRORS, error) ? (error as ApiError) : "internal";
