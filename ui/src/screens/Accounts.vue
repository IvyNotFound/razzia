<script setup lang="ts">
import { nextTick, ref } from "vue";
import type { AccountView, AppSnapshot, StoreId } from "../contract/contract";
import { t } from "../i18n";
import { useSettings } from "../lib/settings";
import { accountText, canLogin, type Message, STORES } from "../lib/text";
import { moment } from "../lib/time";
import EpicConsent from "../parts/EpicConsent.vue";
import SteamWarning from "../parts/SteamWarning.vue";
import StoreLogo from "../parts/StoreLogo.vue";
import ModePicker from "../parts/ModePicker.vue";
import { app, login, logout } from "../store";

const props = defineProps<{ snapshot: AppSnapshot }>();

const { draft, save } = useSettings(() => props.snapshot);
/** Steam prévient seulement, ou est désactivé : se connecter revient à choisir l'ajout automatique. */
const unlinked = (account: AccountView): boolean => !canLogin(account.store, props.snapshot.settings) && account.state !== "connected";
const asking = ref(false);
const reverted = ref(false);
async function answer(accepted: boolean): Promise<void> {
  asking.value = false;
  if (accepted) await linkSteam();
  await nextTick();
  // Les boutons de l'avertissement ont disparu : le clavier revient à ceux de la ligne.
  if (document.activeElement === document.body) document.querySelector<HTMLElement>('[data-store="steam"] .buttons button')?.focus();
}
async function linkSteam(): Promise<void> {
  draft.value.modes.steam = "auto";
  if (!(await save()) || (await login("steam"))) return;
  // Sans connexion, l'ajout automatique ne tient pas. L'enregistrement effacerait l'explication de l'échec.
  const why = app.problem;
  draft.value.modes.steam = "notify";
  await save();
  app.problem = why === "closed_by_user" ? null : why;
  reverted.value = true;
}
async function start(account: AccountView): Promise<void> {
  if (busy(account)) return;
  reverted.value = false;
  if (!unlinked(account)) return void login(account.store);
  asking.value = true;
  // L'avertissement remplace ce bouton : le clavier y entre, sur le choix sans risque.
  await nextTick();
  document.querySelector<HTMLElement>('[data-store="steam"] .warning button')?.focus();
}

/** Epic pas encore connecté : ce que razzia déclarera se lit avant le bouton. */
const declares = (account: AccountView): boolean => account.store === "epic" && account.state !== "connected";

const leaving = ref<StoreId | null>(null);
const dialog = ref<HTMLDialogElement>();

const busy = (account: AccountView): boolean => account.busy || app.pending.has(`login:${account.store}`);

function describe(account: AccountView): Message {
  const store = STORES[account.store];
  const mode = props.snapshot.settings.modes[account.store];
  if (unlinked(account))
    return { what: t("accounts.steam"), todo: `${mode === "off" ? t("accounts.off", { store }) : t("accounts.steam.todo")} ${t("accounts.steam.link")}` };
  if (busy(account)) return { what: t("accounts.busy"), todo: t("accounts.busy.todo", { store }) };
  const text = accountText(account.state, account.store, mode);
  if (text.todo) return text;
  const checked = account.checked_at && t("check.last", { when: moment(account.checked_at, app.now) });
  return { ...text, todo: [t(`mode.${mode}`), checked].filter(Boolean).join(" · ") };
}

async function ask(store: StoreId): Promise<void> {
  leaving.value = store;
  await nextTick();
  dialog.value?.showModal();
}
async function confirm(): Promise<void> {
  const store = leaving.value;
  dialog.value?.close();
  if (!store || !(await logout(store)) || store !== "steam" || draft.value.modes.steam !== "auto") return;
  // Sinon, chaque jeu offert demanderait une connexion.
  draft.value.modes.steam = "notify";
  await save();
}
</script>

<template>
  <header>
    <h1 class="screen-title">{{ t("nav.comptes") }}</h1>
    <p class="dim prose">{{ t("accounts.intro") }}</p>
  </header>
  <ul class="accounts">
    <li v-for="account in snapshot.accounts" :key="account.store" :data-store="account.store" :class="{ declares: declares(account) || (unlinked(account) && asking) }">
      <h2><StoreLogo :store="account.store" /></h2>
      <div class="text">
        <p>{{ describe(account).what }}</p>
        <p class="dim small">{{ describe(account).todo }}</p>
        <template v-if="declares(account)">
          <EpicConsent class="small consent" />
          <ModePicker v-model="draft.modes.epic" store="epic" aria-describedby="epic-consent" @update:model-value="save" />
        </template>
        <template v-if="account.store === 'steam'">
          <SteamWarning v-if="asking" class="warning" :accept="t('steam.warning.login')" @answer="answer" />
          <p v-else-if="reverted" class="small" role="status">{{ t("tour.steam.cancelled", { notify: t("mode.notify") }) }}</p>
        </template>
      </div>
      <div v-if="account.store !== 'steam' || !asking" class="buttons">
        <button
          v-if="account.state !== 'connected'"
          :class="account.state === 'expired' && !unlinked(account) && snapshot.settings.modes[account.store] !== 'off' && !busy(account) ? 'go' : 'quiet'"
          type="button"
          :aria-disabled="busy(account)"
          @click="start(account)"
        >
          {{ t(account.state === "disconnected" || unlinked(account) ? "button.login" : "button.relogin")
          }}<span class="sr">{{ ` : ${STORES[account.store]}` }}</span>
        </button>
        <button
          v-if="account.state !== 'disconnected' && !unlinked(account)"
          class="quiet"
          type="button"
          :aria-disabled="busy(account) || app.pending.has(`logout:${account.store}`)"
          @click="busy(account) || ask(account.store)"
        >
          {{ t("button.logout") }}<span class="sr">{{ ` : ${STORES[account.store]}` }}</span>
        </button>
      </div>
    </li>
  </ul>

  <dialog ref="dialog" aria-labelledby="leave" @close="leaving = null">
    <template v-if="leaving">
      <h2 id="leave" class="screen-title">{{ t("accounts.leave.title", { store: STORES[leaving] }) }}</h2>
      <p>
        {{ t("accounts.leave.text", { store: STORES[leaving] }) }}
      </p>
      <p v-if="leaving === 'steam' && draft.modes.steam === 'auto'">{{ t("accounts.leave.steam", { notify: t("mode.notify") }) }}</p>
      <p class="dim">{{ t("accounts.leave.kept") }}</p>
      <div class="choice">
        <button class="quiet" type="button" autofocus @click="dialog?.close()">{{ t("button.cancel") }}</button>
        <button class="firm" type="button" @click="confirm">{{ t("accounts.leave.confirm") }}</button>
      </div>
    </template>
  </dialog>
</template>

<style scoped>
header p { margin-top: 0.5rem; }
.accounts { max-width: 58rem; }
li { display: grid; grid-template-columns: 5rem minmax(0, 1fr) auto; gap: 1.4rem; align-items: center; min-height: 6.4rem; padding: 1rem 0; border-top: 1px solid var(--line); }
li:last-child { border-bottom: 1px solid var(--line); }
.buttons { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 0.5rem; }
.buttons .go { padding: 0.5rem 0.9rem; font-size: 1rem; }
li h2 { --logo: clamp(2.5rem, 2.1rem + 0.9vw, 3.4rem); line-height: 0; }
li h2 .small { line-height: 1.3; }
.declares { align-items: start; }
.declares .text { grid-column: 2 / -1; }
.declares .buttons { grid-column: 2 / -1; justify-content: flex-start; }
.warning { max-width: 40rem; margin-top: 0.8rem; }
.consent { max-width: 65ch; margin: 0.8rem 0 0.9rem; }
.text p { text-wrap: pretty; }

dialog { max-width: min(34rem, calc(100vw - 3rem)); padding: 1.8rem; border: 1px solid var(--line); border-radius: 14px; background: var(--bg); color: var(--text); }
dialog::backdrop { background: rgb(0 0 0 / 0.62); }
dialog p { margin-top: 0.9rem; text-wrap: pretty; }
.choice { display: flex; justify-content: flex-end; flex-wrap: wrap; gap: 0.6rem; margin-top: 1.6rem; }
.firm { padding: 0.5rem 0.9rem; border: 0; border-radius: 8px; background: var(--text); color: var(--side); font-weight: 600; }
.firm:hover { background: #fff; }
</style>
