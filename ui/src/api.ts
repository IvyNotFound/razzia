import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ApiError, AppSnapshot, GameDetails, History, OfferId, Settings, StoreId } from "./contract/contract";

/** Project page, or a new bug report with the Razzia and Windows versions. */
export type Link = "project" | "bug";

/** The commands of `AppApi` (`crates/contracts/src/api.rs`). */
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
  /** Removes an offer from Home, or puts it back. */
  dismissOffer(offer: OfferId): Promise<void>;
  restoreOffer(offer: OfferId): Promise<void>;
  getDetails(offer: OfferId): Promise<GameDetails>;
  saveSettings(settings: Settings): Promise<void>;
  /** The version found, or `null` if Razzia is up to date. */
  searchUpdate(): Promise<string | null>;
  /** Closes the application before answering: an answer is always an error. */
  installUpdate(): Promise<void>;
  /** Opens an address fixed on the Rust side, in the user's browser. */
  openLink(link: Link): Promise<void>;
  /** Program version, the same as in a bug report. */
  getVersion(): Promise<string>;
  onSnapshot(listener: (snapshot: AppSnapshot) => void): Promise<unknown>;
  /** The current time, frozen with fake data. */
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

/** Anything that is not a contract code is an internal error. */
export const toApiError = (error: unknown): ApiError =>
  typeof error === "string" && Object.hasOwn(API_ERRORS, error) ? (error as ApiError) : "internal";
