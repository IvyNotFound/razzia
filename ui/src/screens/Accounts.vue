<script setup lang="ts">
import { nextTick, ref } from "vue";
import type { AccountView, AppSnapshot, StoreId } from "../contract/contract";
import { t } from "../i18n";
import { useSettings } from "../lib/settings";
import { accountText, canLogin, type Message, STORES } from "../lib/text";
import { moment } from "../lib/time";
import EpicConsent from "../parts/EpicConsent.vue";
import StoreLogo from "../parts/StoreLogo.vue";
import ModePicker from "../parts/ModePicker.vue";
import { app, login, logout } from "../store";

const props = defineProps<{ snapshot: AppSnapshot }>();

const { draft, save } = useSettings(() => props.snapshot);
/** Epic pas encore connecté : ce que razzia déclarera se lit avant le bouton. */
const declares = (account: AccountView): boolean => account.store === "epic" && account.state !== "connected";

const leaving = ref<StoreId | null>(null);
const dialog = ref<HTMLDialogElement>();

const busy = (account: AccountView): boolean => account.busy || app.pending.has(`login:${account.store}`);

function describe(account: AccountView): Message {
  const store = STORES[account.store];
  const mode = props.snapshot.settings.modes[account.store];
  if (!canLogin(account.store, props.snapshot.settings))
    return { what: t("accounts.steam"), todo: mode === "off" ? t("accounts.off", { store }) : t("accounts.steam.todo") };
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
function confirm(): void {
  const store = leaving.value;
  dialog.value?.close();
  if (store) void logout(store);
}
</script>

<template>
  <header>
    <h1 class="screen-title">{{ t("nav.comptes") }}</h1>
    <p class="dim prose">{{ t("accounts.intro") }}</p>
  </header>
  <ul class="accounts">
    <li v-for="account in snapshot.accounts" :key="account.store" :class="{ declares: declares(account) }">
      <h2><StoreLogo :store="account.store" /></h2>
      <div class="text">
        <p>{{ describe(account).what }}</p>
        <p class="dim small">{{ describe(account).todo }}</p>
        <template v-if="declares(account)">
          <EpicConsent class="small consent" />
          <ModePicker v-model="draft.modes.epic" store="epic" aria-describedby="epic-consent" @update:model-value="save" />
        </template>
      </div>
      <div v-if="canLogin(account.store, snapshot.settings)" class="buttons">
        <button
          v-if="account.state !== 'connected'"
          :class="account.state === 'expired' && snapshot.settings.modes[account.store] !== 'off' && !busy(account) ? 'go' : 'quiet'"
          type="button"
          :aria-disabled="busy(account)"
          @click="busy(account) || login(account.store)"
        >
          {{ t(account.state === "disconnected" ? "button.login" : "button.relogin")
          }}<span class="sr">{{ ` : ${STORES[account.store]}` }}</span>
        </button>
        <button
          v-if="account.state !== 'disconnected'"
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
.consent { max-width: 65ch; margin: 0.8rem 0 0.9rem; }
.text p { text-wrap: pretty; }

dialog { max-width: min(34rem, calc(100vw - 3rem)); padding: 1.8rem; border: 1px solid var(--line); border-radius: 14px; background: var(--bg); color: var(--text); }
dialog::backdrop { background: rgb(0 0 0 / 0.62); }
dialog p { margin-top: 0.9rem; text-wrap: pretty; }
.choice { display: flex; justify-content: flex-end; flex-wrap: wrap; gap: 0.6rem; margin-top: 1.6rem; }
.firm { padding: 0.5rem 0.9rem; border: 0; border-radius: 8px; background: var(--text); color: var(--side); font-weight: 600; }
.firm:hover { background: #fff; }
</style>
